import { lazy, Suspense } from 'react';
import { useReviewSheetRequest } from './reviewSheetStore';

/**
 * The sheet's body is loaded the first time a review opens: it brings the diff
 * model and the proposal panes, which most sessions never need, and the shell
 * (which mounts this host) is on every start.
 */
const ReviewSheetFrame = lazy(() => import('./ReviewSheetFrame'));

/**
 * The review sheet, mounted once in the app shell. Draws nothing until
 * something asks for a review through {@link useReviewSheet}.
 *
 * `key` is the request's, so a second request for the same file starts fresh
 * (a new fetch, no leftover picks) instead of showing the first one again.
 */
export function ReviewSheetHost() {
  const request = useReviewSheetRequest();
  if (!request) return null;
  return (
    <Suspense fallback={null}>
      <ReviewSheetFrame key={request.key} request={request} />
    </Suspense>
  );
}
