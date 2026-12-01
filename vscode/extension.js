const { spawn } = require("node:child_process");
const path = require("node:path");
const vscode = require("vscode");

const PART_FILE = /^part_(\d)\.py$/;

let output;
let status;

/** Year, day, and part for a solution file, or undefined. */
function puzzleFor(file) {
  const part = path.basename(file).match(PART_FILE)?.[1];
  const day = path.basename(path.dirname(file)).match(/^day-(\d+)$/)?.[1];
  const year = path
    .basename(path.dirname(path.dirname(file)))
    .match(/^year-(\d+)$/)?.[1];
  if (!part || !day || !year) {
    return undefined;
  }
  return { year: +year, day: +day, part: +part };
}

function activeFile() {
  const document = vscode.window.activeTextEditor?.document;
  if (!document || document.uri.scheme !== "file") {
    return undefined;
  }
  return document;
}

/** Runs `aoc --part N <command>` in the file's directory. */
function aoc({ command, file }) {
  const puzzle = puzzleFor(file);
  const args = puzzle ? ["--part", String(puzzle.part), command] : [command];
  const bin = vscode.workspace.getConfiguration("aoc").get("path");
  output.appendLine(`$ ${bin} ${args.join(" ")}`);
  output.show(true);
  return new Promise((resolve) => {
    let stdout = "";
    const proc = spawn(bin, args, { cwd: path.dirname(file) });
    proc.stdout.on("data", (data) => {
      stdout += data;
      output.append(data.toString());
    });
    proc.stderr.on("data", (data) => output.append(data.toString()));
    proc.on("error", (error) => {
      output.appendLine(error.message);
      resolve({ ok: false, stdout, error: error.message });
    });
    proc.on("close", (code) => resolve({ ok: code === 0, stdout }));
  });
}

async function download(file) {
  const result = await aoc({ command: "download", file });
  if (result.ok) {
    vscode.window.showInformationMessage("AoC: input downloaded");
  } else {
    vscode.window.showErrorMessage(`AoC download failed${detail(result)}`);
  }
  return result.ok;
}

async function run(file) {
  const result = await aoc({ command: "run", file });
  if (result.ok) {
    vscode.window.showInformationMessage(`AoC answer: ${result.stdout.trim()}`);
  } else {
    vscode.window.showErrorMessage(`AoC run failed${detail(result)}`);
  }
  return result.ok;
}

async function submit(file) {
  const result = await aoc({ command: "submit", file });
  const message = result.stdout.trim() || result.error || "see output";
  if (result.ok) {
    vscode.window.showInformationMessage(`AoC: ${message}`);
  } else {
    vscode.window.showWarningMessage(`AoC: ${message}`);
  }
  return result.ok;
}

function detail({ error }) {
  return error ? `: ${error}` : " (see output)";
}

/** Wraps an action to use the active (saved) solution file. */
function withFile(action) {
  return async (uri) => {
    const document = uri
      ? await vscode.workspace.openTextDocument(uri)
      : activeFile();
    if (!document) {
      vscode.window.showErrorMessage("AoC: open a part_N.py file first");
      return;
    }
    await document.save();
    await action(document.fileName);
  };
}

function codeLensProvider() {
  return {
    provideCodeLenses(document) {
      if (!puzzleFor(document.fileName)) {
        return [];
      }
      const range = new vscode.Range(0, 0, 0, 0);
      const lens = (title, command) =>
        new vscode.CodeLens(range, {
          title,
          command,
          arguments: [document.uri],
        });
      return [
        lens("▶ Run", "aoc.run"),
        lens("⬆ Submit", "aoc.submit"),
        lens("▶⬆ Run & Submit", "aoc.runAndSubmit"),
        lens("⬇ Download", "aoc.download"),
        lens("Puzzle", "aoc.openPuzzle"),
      ];
    },
  };
}

function updateStatus() {
  const document = activeFile();
  const puzzle = document && puzzleFor(document.fileName);
  if (!puzzle) {
    status.hide();
    return;
  }
  const day = String(puzzle.day).padStart(2, "0");
  status.text = `$(play) AoC ${puzzle.year}/${day} p${puzzle.part}`;
  status.tooltip = "Run this part";
  status.command = "aoc.run";
  status.show();
}

function activate(context) {
  output = vscode.window.createOutputChannel("Advent of Code");
  status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left);

  const commands = {
    "aoc.download": withFile(download),
    "aoc.run": withFile(run),
    "aoc.submit": withFile(submit),
    "aoc.runAndSubmit": withFile(async (file) => {
      if (await run(file)) {
        await submit(file);
      }
    }),
    "aoc.openPuzzle": withFile(async (file) => {
      const { year, day } = puzzleFor(file) ?? {};
      if (year) {
        await vscode.env.openExternal(
          vscode.Uri.parse(`https://adventofcode.com/${year}/day/${day}`),
        );
      }
    }),
  };

  context.subscriptions.push(
    output,
    status,
    ...Object.entries(commands).map(([id, fn]) =>
      vscode.commands.registerCommand(id, fn),
    ),
    vscode.languages.registerCodeLensProvider(
      { language: "python", scheme: "file" },
      codeLensProvider(),
    ),
    vscode.window.onDidChangeActiveTextEditor(updateStatus),
  );
  updateStatus();
}

function deactivate() {}

module.exports = { activate, deactivate };
