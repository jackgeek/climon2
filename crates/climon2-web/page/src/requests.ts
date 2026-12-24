// The requests of one connection (web view protocol, Requests): each has a
// number above that of every one before it, whatever it asks for.

export class Requests {
  private last = 0;

  constructor(private readonly send: (message: string) => void) {}

  /** Sends the request `type` with `fields`, and returns its number. */
  make(type: string, fields: object): number {
    this.last += 1;
    this.send(JSON.stringify({ type, id: this.last, ...fields }));
    return this.last;
  }
}
