// A type error of each kind that `cargo xtask page-gate` must find in the
// page: a wrong type, what only a strict check finds, and what the page's
// browser does not have.
export function width(host: HTMLElement): string {
  return host.clientWidth; // fault: TS2322
}

export function twice(value) { // fault: TS7006
  return value * 2;
}

export const page = document.getElementById("terminal").id; // fault: TS2531

export const home = Bun.env.HOME; // fault: TS2868
