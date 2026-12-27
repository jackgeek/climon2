export const help = [
  "Simulated shell · parser-playground",
  "ls · help · echo TEXT · sleep 0-60",
  "Use whole seconds. Ctrl+C interrupts.",
  "Quote with ' or \" or escape with \\.",
  "Chain commands: sleep 3 && echo Done!",
  "Up/Down recalls the last 100 lines.",
].join("\r\n");

// Parse the entire line first. A bad command, unlike bad syntax, only
// matters when execution reaches it.
export function parse(line: string): string[][] | undefined {
  const chain: string[][] = [];
  let args: string[] = [];
  let word: string | undefined;
  let quote = "";
  const flush = () => {
    if (word !== undefined) args.push(word);
    word = undefined;
  };
  if (/[\x00-\x08\x0a-\x1f\x7f-\x9f]/.test(line)) return;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i];
    if (ch === quote) {
      quote = "";
    } else if (ch === "\\" && quote !== "'") {
      const next = line[i + 1];
      if (!next) return;
      if (quote === '"' && next !== '"' && next !== "\\") word += "\\";
      else {
        word = (word ?? "") + next;
        i++;
      }
    } else if (quote) {
      word += ch;
    } else if (ch === "'" || ch === '"') {
      quote = ch;
      word ??= "";
    } else if (ch === " " || ch === "\t") {
      flush();
    } else if (ch === "&" && line[i + 1] === "&") {
      flush();
      if (!args.length) return;
      chain.push(args);
      args = [];
      i++;
    } else if ("&|;<>$`(){}*?[]~".includes(ch)) return;
    else word = (word ?? "") + ch;
  }
  flush();
  if (quote || !args.length) return;
  chain.push(args);
  return chain;
}

export class Shell {
  private history: string[] = [];
  private position = 0;
  private unfinished = "";
  private timer?: number;

  constructor(private write: (text: string) => void, private changed: () => void) {}

  get busy() { return this.timer !== undefined; }

  recall(draft: string, direction: number) {
    if (this.position === this.history.length) this.unfinished = draft;
    this.position = Math.max(0, Math.min(this.history.length, this.position + direction));
    return this.history[this.position] ?? this.unfinished;
  }

  interrupt() {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.position = this.history.length;
    this.unfinished = "";
  }

  submit(line: string) {
    if (this.busy) {
      this.write("Command running — interrupt first\r\n");
      return;
    }
    this.history.push(line);
    if (this.history.length > 100) this.history.shift();
    this.position = this.history.length;
    const commands = parse(line);
    if (!commands) {
      this.write("Syntax error. Try help.\r\n$ ");
      return;
    }
    let index = 0;
    let deadline = performance.now();
    const resume = () => {
      this.timer = undefined;
      let count = 0;
      while (true) {
        const wait = deadline - performance.now();
        if (wait > 0 || (count === 32 && index < commands.length)) {
          this.timer = window.setTimeout(resume, Math.max(0, Math.ceil(wait)));
          this.changed();
          return;
        }
        if (index === commands.length) break;
        const [name, ...args] = commands[index++];
        count++;
        if (name === "sleep") {
          if (args.length !== 1 || !/^\d+$/.test(args[0]) || Number(args[0]) > 60) {
            this.write("Usage: sleep N (whole seconds, 0-60)\r\n");
            break;
          }
          deadline += Number(args[0]) * 1000;
        } else if (name === "ls" || name === "help") {
          if (args.length) {
            this.write(`Usage: ${name} (no arguments)\r\n`);
            break;
          }
          this.write(name === "ls" ? "README.md\r\nsrc/\r\ntests/\r\npackage.json\r\n" : help + "\r\n");
        } else if (name === "echo") {
          this.write(args.join(" ") + "\r\n");
        } else {
          this.write("Command not supported. Try help.\r\n");
          break;
        }
      }
      this.write("$ ");
      this.changed();
    };
    resume();
  }
}
