// The requests of one connection (web view protocol, Requests): each has a
// number above that of every one before it, whatever it asks for.

export class Requests {
  private last = 0;

  constructor(private readonly send: (message: string) => void) {}

  /** The number of a request that is sent elsewhere, from now on. */
  number(): number {
    this.last += 1;
    return this.last;
  }

  /** Sends the request `type` with `fields`, and returns its number. */
  make(type: string, fields: object): number {
    const id = this.number();
    this.send(JSON.stringify({ type, id, ...fields }));
    return id;
  }
}
