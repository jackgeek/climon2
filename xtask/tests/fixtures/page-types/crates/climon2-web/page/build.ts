// The build runs on Bun, where there is no document.
export const bytes: string = await Bun.file("a").arrayBuffer(); // fault: TS2322
document.title = bytes; // fault: TS2584
