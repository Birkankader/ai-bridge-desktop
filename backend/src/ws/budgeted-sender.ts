import { mkdtemp, open, rm, type FileHandle } from 'fs/promises';
import { tmpdir } from 'os';
import { join } from 'path';

interface Socket {
  readonly readyState: number;
  readonly bufferedAmount: number;
  send(data: string, callback: (error?: Error) => void): void;
}

interface Options {
  memoryBytes?: number;
  diskBytes?: number;
  socketBytes?: number;
  spoolRoot?: string;
  /** Non-awaitable diagnostic producers may explicitly choose to close instead. */
  overflow?: 'wait' | 'close';
  onPressureChange?: (pressured: boolean) => void;
  onError: (error: Error) => void;
}

/** One bounded ring file, with no growing segment index or consumed-file prefix.
 * Only the sender's single pump accesses this object; disposal waits for that pump. */
class DiskFifo {
  private directory: string | undefined;
  private file: FileHandle | undefined;
  private readOffset = 0;
  private writeOffset = 0;
  count = 0;
  bytes = 0;

  constructor(private readonly root: string, readonly capacity: number) {}

  async append(data: string): Promise<void> {
    const payload = Buffer.from(data, 'utf8');
    const size = payload.length + 4;
    if (size > this.capacity - this.bytes) throw new Error('WebSocket disk capacity reservation exceeded');
    if (!this.file) {
      this.directory = await mkdtemp(join(this.root, 'ai-bridge-ws-'));
      this.file = await open(join(this.directory, 'outbound.queue'), 'wx+', 0o600);
    }
    const header = Buffer.allocUnsafe(4);
    header.writeUInt32BE(payload.length);
    await this.write(header);
    await this.write(payload);
    this.bytes += size;
    this.count++;
  }

  private async write(buffer: Buffer): Promise<void> {
    let offset = 0;
    while (offset < buffer.length) {
      const size = Math.min(buffer.length - offset, this.capacity - this.writeOffset);
      const { bytesWritten } = await this.file!.write(buffer, offset, size, this.writeOffset);
      if (!bytesWritten) throw new Error('Incomplete WebSocket spool write');
      offset += bytesWritten;
      this.writeOffset = (this.writeOffset + bytesWritten) % this.capacity;
    }
  }

  private async read(buffer: Buffer): Promise<void> {
    let offset = 0;
    while (offset < buffer.length) {
      const size = Math.min(buffer.length - offset, this.capacity - this.readOffset);
      const { bytesRead } = await this.file!.read(buffer, offset, size, this.readOffset);
      if (!bytesRead) throw new Error('Incomplete WebSocket spool record');
      offset += bytesRead;
      this.readOffset = (this.readOffset + bytesRead) % this.capacity;
    }
  }

  async shift(): Promise<string> {
    const header = Buffer.allocUnsafe(4);
    await this.read(header);
    const size = header.readUInt32BE();
    if (size > this.bytes - 4) throw new Error('Invalid WebSocket spool record length');
    const payload = Buffer.allocUnsafe(size);
    await this.read(payload);
    this.bytes -= size + 4;
    this.count--;
    return payload.toString('utf8');
  }

  async dispose(): Promise<void> {
    const file = this.file;
    const directory = this.directory;
    this.file = undefined;
    this.directory = undefined;
    this.count = this.bytes = this.readOffset = this.writeOffset = 0;
    try { await file?.close(); }
    finally {
      // This path can only be the private directory returned by our mkdtemp.
      if (directory) await rm(directory, { recursive: true, force: true });
    }
  }
}

interface Frame { data: string; bytes: number; diskBytes: number }
interface Admission { frame: Frame; resolve: () => void }

/** Ordered, bounded buffering for a healthy open connection.
 * Producers MUST await send: a full queue suspends admission, rather than hiding
 * an unlimited async write chain. Each active producer retains its current frame
 * until admitted. CLI/input readers must also pause at that boundary.
 * Budgets exclude one socket frame and one disk I/O scratch buffer. A frame larger
 * than RAM waits for a direct socket turn; it never exceeds the disk quota.
 * This is not an application ACK or a reconnect/crash journal. */
export class BudgetedWebSocketSender {
  private readonly queue: Frame[] = [];
  private readonly admissions: Admission[] = [];
  private memoryBytes = 0;
  private sending = false;
  private disposed = false;
  private timer: NodeJS.Timeout | undefined;
  private immediate: NodeJS.Immediate | undefined;
  private pumping: Promise<void> | undefined;
  private disposal: Promise<void> | undefined;
  private pressured = false;
  private admitting = false;
  private readonly disk: DiskFifo;
  private readonly memoryLimit: number;
  private readonly socketLimit: number;

  constructor(private readonly socket: Socket, private readonly options: Options) {
    this.memoryLimit = options.memoryBytes ?? 2 * 1024 * 1024;
    this.socketLimit = options.socketBytes ?? 256 * 1024;
    const diskBytes = options.diskBytes ?? 64 * 1024 * 1024;
    for (const value of [this.memoryLimit, this.socketLimit, diskBytes]) {
      if (!Number.isSafeInteger(value) || value < 0) throw new Error('Invalid WebSocket buffer budget');
    }
    this.disk = new DiskFifo(options.spoolRoot ?? tmpdir(), diskBytes);
  }

  get pendingMemoryBytes(): number { return this.memoryBytes; }
  get pendingDiskBytes(): number { return this.disk.bytes; }
  get isBackpressured(): boolean { return this.pressured; }

  send(data: string): Promise<void> {
    if (this.disposed) return Promise.resolve();
    if (this.socket.readyState !== 1) return this.dispose();
    const frame = { data, bytes: 64 + data.length * 2, diskBytes: 4 + Buffer.byteLength(data, 'utf8') };
    if (!this.admissions.length && this.admit(frame)) return Promise.resolve();
    if (this.options.overflow === 'close') {
      this.fail(new Error('Log WebSocket buffer quota exceeded; log delivery stopped'));
      return this.disposal!;
    }
    const pending = new Promise<void>(resolve => this.admissions.push({ frame, resolve }));
    this.updatePressure();
    this.schedulePump();
    return pending;
  }

  private canWrite(): boolean { return !this.sending && this.socket.bufferedAmount < this.socketLimit; }

  private admit(frame: Frame): boolean {
    if (!this.pumping && !this.queue.length && !this.disk.count && this.canWrite()) {
      this.write(frame.data);
      return true;
    }
    if (this.memoryBytes + frame.bytes > this.memoryLimit) return false;
    this.queue.push(frame);
    this.memoryBytes += frame.bytes;
    this.schedulePump();
    return true;
  }

  private admitWaiting(): void {
    // A transport adapter may invoke send's callback synchronously. Do not
    // re-enter admission before the current waiter has been removed.
    if (this.admitting) return;
    this.admitting = true;
    try {
      while (!this.disposed && this.admissions.length) {
        const pending = this.admissions[0];
        if (!this.admit(pending.frame)) break;
        // A synchronous send failure disposes and resolves the entire list.
        if (this.admissions[0] === pending) this.admissions.shift();
        pending.resolve();
      }
    } finally {
      this.admitting = false;
      this.updatePressure();
    }
  }

  private updatePressure(): void {
    const pressured = this.admissions.length > 0;
    if (pressured !== this.pressured) {
      this.pressured = pressured;
      this.options.onPressureChange?.(pressured);
    }
  }

  private write(data: string): void {
    this.sending = true;
    try {
      this.socket.send(data, error => {
        if (this.disposed) return;
        this.sending = false;
        if (error) this.fail(error);
        else { this.admitWaiting(); this.schedulePump(); }
      });
    } catch (error) { this.fail(error); }
  }

  private schedulePump(): void {
    if (this.disposed || this.immediate || this.pumping) return;
    this.immediate = setImmediate(() => {
      this.immediate = undefined;
      this.pumping = this.pump().catch(error => this.fail(error)).finally(() => {
        this.pumping = undefined;
        if (this.disposed) return;
        this.admitWaiting();
        if (this.canWrite() && (this.queue.length || this.disk.count)) this.schedulePump();
      });
    });
    this.immediate.unref();
  }

  private async pump(): Promise<void> {
    for (let batch = 0; batch < 32 && !this.disposed; batch++) {
      if (this.socket.readyState !== 1) { void this.dispose(); return; }
      if (this.canWrite() && this.disk.count) {
        const data = await this.disk.shift();
        if (this.disposed) return;
        this.write(data);
        this.admitWaiting();
        continue;
      }
      if (this.canWrite() && this.queue.length) {
        const frame = this.queue.shift()!;
        this.memoryBytes -= frame.bytes;
        this.write(frame.data);
        this.admitWaiting();
        continue;
      }
      const frame = this.queue[0];
      if (frame && frame.diskBytes <= this.disk.capacity - this.disk.bytes) {
        await this.disk.append(frame.data);
        if (this.disposed) return;
        this.queue.shift();
        this.memoryBytes -= frame.bytes;
        this.admitWaiting();
        continue;
      }
      if (!frame && !this.disk.count) await this.disk.dispose();
      if (!this.sending && (this.queue.length || this.disk.count || this.admissions.length) && !this.timer) {
        this.timer = setTimeout(() => { this.timer = undefined; this.schedulePump(); }, 25);
        this.timer.unref();
      }
      return;
    }
    if (this.queue.length && this.queue[0].diskBytes <= this.disk.capacity - this.disk.bytes) {
      this.immediate = setImmediate(() => { this.immediate = undefined; this.schedulePump(); });
      this.immediate.unref();
    }
  }

  private fail(error: unknown): void {
    if (this.disposed) return;
    void this.dispose();
    this.options.onError(error instanceof Error ? error : new Error(String(error)));
  }

  dispose(): Promise<void> {
    if (this.disposal) return this.disposal;
    this.disposed = true;
    if (this.timer) clearTimeout(this.timer);
    if (this.immediate) clearImmediate(this.immediate);
    this.timer = this.immediate = undefined;
    this.queue.length = this.memoryBytes = 0;
    for (const pending of this.admissions.splice(0)) pending.resolve();
    this.disposal = (async () => {
      await this.pumping;
      try { await this.disk.dispose(); }
      catch (error) { this.options.onError(error instanceof Error ? error : new Error(String(error))); }
    })();
    this.updatePressure();
    return this.disposal;
  }
}
