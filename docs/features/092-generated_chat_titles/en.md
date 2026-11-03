# Generated chat titles

A built-in chat used to be named after the first 100 characters of your first message. After its first reply it now gets a short title written by your model, in the language of your message.

## What changes for you

- **Better names in the session rail**, a moment after the first reply.
- **Your title wins.** A chat you renamed is never renamed for you, even if you do it while the title is being asked for.
- **Nothing can go wrong for the chat.** The request is separate from the turn: if it fails, the chat keeps the title from your first message and the failure is only logged.

## What to keep in mind

- **It costs one short request** to the provider of the chat's profile, with no tools and with low reasoning effort when the profile sets an effort. To turn it off, use **Settings › Behaviour & permissions › Generate chat titles**. The choice is global.
- **It sends a little of the chat**: up to 4000 characters each of your first message and the first reply, to the same provider that already received them.
- **Only the first turn of a new chat asks.** Child chats do not.
- **The request does not show in the chat's records**, because it can finish after the turn has ended.
