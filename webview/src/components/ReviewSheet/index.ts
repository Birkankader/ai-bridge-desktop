/**
 * The review sheet: where a file edit is reviewed in the desktop app (board 2B).
 *
 *   useReviewSheet()   open a pending proposal, open the edits already made, close
 *   <ReviewSheetHost/> the sheet itself; mounted once, in the app shell
 */
export { useReviewSheet } from './useReviewSheet';
export type { ReviewSheetControls } from './useReviewSheet';
export { ReviewSheetHost } from './ReviewSheetHost';
