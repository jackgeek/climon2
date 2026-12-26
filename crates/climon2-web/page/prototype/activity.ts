// The simulated Shell has no OSC 133 prompt markers or explicit program reports.
// Sample its plain-text viewport, not renderer writes or restoration messages.
export class ShellActivity {
  private timer?: number;
  private baseline: { columns: number; rows: number; text: string };
  private deadline = 0;
  private typing = false;

  constructor(
    private viewport: () => { columns: number; rows: number; text: string },
    private changed: (attention: boolean) => void,
  ) {
    this.baseline = viewport();
  }

  get running() {
    return this.typing || this.deadline !== 0;
  }

  input() {
    clearTimeout(this.timer);
    this.typing = true;
    this.deadline = 0;
    this.timer = window.setTimeout(() => {
      this.typing = false;
      this.baseline = this.viewport();
      this.changed(false);
      this.schedule();
    }, 2000);
  }

  private schedule() {
    const delay = 500 + Math.floor(Math.random() * 1001);
    const left = this.deadline ? this.deadline - performance.now() : delay;
    this.timer = window.setTimeout(() => this.sample(), Math.min(delay, Math.ceil(left)));
  }

  private sample() {
    const now = performance.now();
    const before = this.baseline;
    const next = this.baseline = this.viewport();
    const resized = before.columns !== next.columns || before.rows !== next.rows;
    if (resized ? this.running : before.text !== next.text) {
      const started = !this.running;
      this.deadline = now + 10000;
      if (started) this.changed(false);
    } else if (this.deadline && now >= this.deadline) {
      this.deadline = 0;
      this.changed(true);
    }
    this.schedule();
  }
}
