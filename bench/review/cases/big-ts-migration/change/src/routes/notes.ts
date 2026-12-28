import { resource } from "../resource.js";

export const { list: listNotes, show: showNote, archive: archiveNote } = resource({
  table: "notes",
  orderBy: "id DESC",
  fields: {
    text: "body",
    authorId: "author_id",
  },
});
