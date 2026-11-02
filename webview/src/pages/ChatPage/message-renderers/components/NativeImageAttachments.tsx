import { useQueries } from '@tanstack/react-query';
import { useBridge } from '@/hooks/useBridge';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { ContentBlockType, type ImageBlockDto, type ImageSourceDto } from '@/dto/message/ContentBlockDto';
import { MessageType } from '@/shared';
import type { NativeImageRecord } from '@/types';
import { ImageAttachments } from './ImageAttachments';

interface NativeImageAttachmentsProps {
  images: NativeImageRecord[];
  sessionId?: string;
}

/**
 * The images a built-in agent send carried. The journal keeps only their records, so the bytes are
 * read from the session's stored copies when the bubble is drawn; a stored file is named by its hash
 * and never changes. An image that cannot be read any more shows its name instead.
 */
export function NativeImageAttachments({ images, sessionId }: NativeImageAttachmentsProps) {
  const { send, isConnected } = useBridge();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const results = useQueries({
    queries: images.map(image => ({
      queryKey: [MessageType.GET_NATIVE_IMAGE, sessionId, image.path],
      enabled: isConnected && !!workingDir && !!sessionId,
      staleTime: Infinity,
      retry: false,
      queryFn: () => send<{ mimeType: string; base64: string }>(MessageType.GET_NATIVE_IMAGE, {
        workingDir, sessionId, path: image.path, sha256: image.sha256, bytes: image.bytes,
      }),
    })),
  });
  const loaded = results.flatMap((result): ImageBlockDto[] => result.data ? [{
    type: ContentBlockType.Image,
    source: { type: 'base64', media_type: result.data.mimeType, data: result.data.base64 } as ImageSourceDto,
  } as ImageBlockDto] : []);

  return (
    <div className="flex flex-wrap justify-end gap-2">
      {loaded.length > 0 && <ImageAttachments images={loaded} />}
      {results.map((result, index) => {
        if (result.data) return null;
        const name = images[index].fileName;
        return result.isError || !workingDir || !sessionId
          ? <span key={images[index].path} className="rounded-md border border-border-default bg-surface-hover px-2 py-1 text-[0.8462rem] text-text-secondary">{name}</span>
          : <div key={images[index].path} aria-hidden="true" className="h-[60px] w-[110px] animate-pulse rounded-md border border-border-default bg-surface-hover" />;
      })}
    </div>
  );
}
