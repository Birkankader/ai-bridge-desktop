/**
 * Backpressure the transport, not an unbounded chain of request promises.
 * ws.pause() stops subsequent TCP reads; messages already decoded from its
 * current read are kept in order until a handler slot becomes available.
 */
export class WebSocketRequestFlow<T> {
  private readonly pending: T[] = [];
  private active = 0;
  private pressured = false;
  private paused = false;
  private disposed = false;

  constructor(
    private readonly socket: { pause(): void; resume(): void },
    private readonly handle: (message: T) => Promise<void> | void,
    private readonly onError: (error: unknown, message: T) => void,
    private readonly isControl: (message: T) => boolean,
    private readonly isInteractive: (message: T) => boolean,
    private readonly concurrency = 16,
  ) {}

  receive(message: T): void {
    if (this.disposed) return;
    // LOGIN waits for a later SUBMIT_LOGIN_CODE. Interactive/control handlers
    // must not occupy all ordinary slots and prevent their own reply arriving.
    if (this.isControl(message) || this.isInteractive(message)) {
      this.run(message, false);
    } else if (!this.pressured && this.active < this.concurrency && this.pending.length === 0) {
      this.run(message, true);
    } else {
      this.pending.push(message);
    }
    this.updateTransport();
  }

  setPressure(pressured: boolean): void {
    if (this.disposed) return;
    this.pressured = pressured;
    this.drain();
  }

  dispose(): void {
    this.disposed = true;
    this.pending.length = 0;
  }

  private run(message: T, counted: boolean): void {
    if (counted) this.active++;
    void Promise.resolve().then(() => this.handle(message))
      .catch(error => this.onError(error, message))
      .finally(() => {
        if (counted) this.active--;
        this.drain();
      });
  }

  private drain(): void {
    if (this.disposed) return;
    while (!this.pressured && this.active < this.concurrency && this.pending.length > 0) {
      this.run(this.pending.shift()!, true);
    }
    this.updateTransport();
  }

  private updateTransport(): void {
    const paused = this.pressured || this.active >= this.concurrency || this.pending.length > 0;
    if (paused === this.paused) return;
    this.paused = paused;
    if (paused) this.socket.pause();
    else this.socket.resume();
  }
}
