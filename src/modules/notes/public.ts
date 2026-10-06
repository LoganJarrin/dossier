// Public surface of the notes module. Other modules import ONLY from here.
export { CommentsPanel, CommentCountBadge } from "./comments/CommentsPanel";
export type { CommentsPanelProps } from "./comments/CommentsPanel";
export { useComments } from "./comments/api";
export type { Comment, CommentAnchor } from "./comments/api";
