export enum AttachmentType {
  Image = 'image',
  File = 'file',
  Folder = 'folder',
  /** A team template of the built-in agent, picked for this one message. */
  Team = 'team',
}

export abstract class Attachment {
  readonly id: string;
  abstract readonly type: AttachmentType;

  constructor() {
    this.id = crypto.randomUUID();
  }

  abstract get displayLabel(): string;
  abstract get isPreviewable(): boolean;
  abstract toPayload(): AttachmentPayload;
}

export class ImageAttachment extends Attachment {
  readonly type = AttachmentType.Image;
  readonly fileName: string;
  readonly mimeType: string;
  readonly base64: string;
  readonly size: number;

  constructor(params: { fileName: string; mimeType: string; base64: string; size: number }) {
    super();
    this.fileName = params.fileName;
    this.mimeType = params.mimeType;
    this.base64 = params.base64;
    this.size = params.size;
  }

  get displayLabel(): string {
    return this.fileName;
  }

  get isPreviewable(): boolean {
    return true;
  }

  get dataUrl(): string {
    return `data:${this.mimeType};base64,${this.base64}`;
  }

  toPayload(): ImageAttachmentPayload {
    return new ImageAttachmentPayload({
      fileName: this.fileName,
      mimeType: this.mimeType,
      base64: this.base64,
    });
  }
}

export class FileAttachment extends Attachment {
  readonly type = AttachmentType.File;
  readonly fileName: string;
  readonly absolutePath: string;
  readonly size?: number;

  constructor(params: { fileName: string; absolutePath: string; size?: number }) {
    super();
    this.fileName = params.fileName;
    this.absolutePath = params.absolutePath;
    this.size = params.size;
  }

  get displayLabel(): string {
    return this.fileName;
  }

  get isPreviewable(): boolean {
    return false;
  }

  toPayload(): FileAttachmentPayload {
    return new FileAttachmentPayload({
      fileName: this.fileName,
      absolutePath: this.absolutePath,
    });
  }
}

export class FolderAttachment extends Attachment {
  readonly type = AttachmentType.Folder;
  readonly folderName: string;
  readonly absolutePath: string;

  constructor(params: { folderName: string; absolutePath: string }) {
    super();
    this.folderName = params.folderName;
    this.absolutePath = FolderAttachment.normalizeTrailingSeparator(params.absolutePath);
  }

  /**
   * Ensures the path ends with exactly one separator, matching the separator
   * already used in the path so that mixed separators (e.g. "C:\a\b/") are
   * never produced.
   *
   * Rules:
   *  - Already ends with `/` or `\` → return as-is.
   *  - Contains `\` (Windows path) → append `\`.
   *  - Otherwise (POSIX or forward-slash path) → append `/`.
   */
  static normalizeTrailingSeparator(path: string): string {
    if (/[/\\]$/.test(path)) {
      return path;
    }
    return path.includes('\\') ? path + '\\' : path + '/';
  }

  get displayLabel(): string {
    return this.folderName + '/';
  }

  get isPreviewable(): boolean {
    return false;
  }

  toPayload(): FolderAttachmentPayload {
    return new FolderAttachmentPayload({
      folderName: this.folderName,
      absolutePath: this.absolutePath,
    });
  }
}

/** Only the id goes to the core, which reads the template itself; the name is for the chip. */
export class TeamAttachment extends Attachment {
  readonly type = AttachmentType.Team;
  readonly templateId: string;
  readonly name: string;

  constructor(params: { templateId: string; name: string }) {
    super();
    this.templateId = params.templateId;
    this.name = params.name;
  }

  get displayLabel(): string {
    return this.name;
  }

  get isPreviewable(): boolean {
    return false;
  }

  toPayload(): TeamAttachmentPayload {
    return new TeamAttachmentPayload({ id: this.templateId, name: this.name });
  }
}

export abstract class AttachmentPayload {
  abstract readonly type: AttachmentType;
}

export class ImageAttachmentPayload extends AttachmentPayload {
  readonly type = AttachmentType.Image;
  readonly fileName: string;
  readonly mimeType: string;
  readonly base64: string;

  constructor(params: { fileName: string; mimeType: string; base64: string }) {
    super();
    this.fileName = params.fileName;
    this.mimeType = params.mimeType;
    this.base64 = params.base64;
  }
}

export class FileAttachmentPayload extends AttachmentPayload {
  readonly type = AttachmentType.File;
  readonly fileName: string;
  readonly absolutePath: string;

  constructor(params: { fileName: string; absolutePath: string }) {
    super();
    this.fileName = params.fileName;
    this.absolutePath = params.absolutePath;
  }
}

export class FolderAttachmentPayload extends AttachmentPayload {
  readonly type = AttachmentType.Folder;
  readonly folderName: string;
  readonly absolutePath: string;

  constructor(params: { folderName: string; absolutePath: string }) {
    super();
    this.folderName = params.folderName;
    this.absolutePath = params.absolutePath;
  }
}

export class TeamAttachmentPayload extends AttachmentPayload {
  readonly type = AttachmentType.Team;
  readonly id: string;
  readonly name: string;

  constructor(params: { id: string; name: string }) {
    super();
    this.id = params.id;
    this.name = params.name;
  }
}

export const ATTACHMENT_LIMITS = {
  MAX_FILE_SIZE: 10 * 1024 * 1024,
  ALLOWED_IMAGE_MIME_TYPES: ['image/png', 'image/jpeg', 'image/gif', 'image/webp'] as const,
} as const;

export function isImageAttachment(att: Attachment): att is ImageAttachment {
  return att.type === AttachmentType.Image;
}

export function isFileAttachment(att: Attachment): att is FileAttachment {
  return att.type === AttachmentType.File;
}

export function isFolderAttachment(att: Attachment): att is FolderAttachment {
  return att.type === AttachmentType.Folder;
}

export function isTeamAttachment(att: Attachment): att is TeamAttachment {
  return att.type === AttachmentType.Team;
}

/**
 * An attachment rebuilt from what a send carried, such as a message the core hands back to be sent
 * again in a new chat. Its payload is the same as the one it was built from. Anything that is not
 * a known attachment with its data is left out.
 */
export function attachmentFromPayload(payload: unknown): Attachment | null {
  if (!payload || typeof payload !== 'object') return null;
  const value = payload as Record<string, unknown>;
  const text = (key: string) => (typeof value[key] === 'string' ? value[key] as string : '');
  switch (value.type) {
    case AttachmentType.Image:
      return text('base64')
        ? new ImageAttachment({
          fileName: text('fileName'),
          mimeType: text('mimeType'),
          base64: text('base64'),
          size: Math.floor(text('base64').length * 3 / 4),
        })
        : null;
    case AttachmentType.File:
      return text('absolutePath')
        ? new FileAttachment({ fileName: text('fileName'), absolutePath: text('absolutePath') })
        : null;
    case AttachmentType.Folder:
      return text('absolutePath')
        ? new FolderAttachment({ folderName: text('folderName'), absolutePath: text('absolutePath') })
        : null;
    case AttachmentType.Team:
      return text('id') ? new TeamAttachment({ templateId: text('id'), name: text('name') }) : null;
    default:
      return null;
  }
}
