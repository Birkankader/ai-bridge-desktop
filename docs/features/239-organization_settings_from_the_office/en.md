# Your organization's settings, from the office server

If your team has its own [office](../../desktop/OFFICE.md), the app now gets your organization's settings from there. Everybody
installs the same public release, nobody copies a file, and an update of the app does not lose them.

## For everyone in the office

There is nothing to do. While the app is connected to the office, it takes the settings by itself, usually within a minute:

- the address of the model gateway and the models to start with (you still enter your own key);
- the addresses of Jira, Bitbucket and Confluence (you still paste your own tokens);
- where bug reports go;
- the team's own agents.

What you set yourself stays yours: the app only fills what is empty. The settings are kept on your computer, so they also
work while the office is off or cannot be reached. Settings › Jira, Bitbucket & Office shows under **Office server** when they
came.

A new computer needs the address of the office once, in that same place. The rest follows.

**When an address changes**, for example because Jira moved, the new one arrives by itself. A token you saved belongs to the old
server, so the app does not send it to the new one: it asks you to paste a token again. A gateway you already use stays as it is.

## For the admin of the office

1. Update the office server to a version that has this, and open its admin pages.
2. Open **Kurum ayarları** and choose the files: `organization.env`, and the `.md` file of each agent. They are the files of an
   organization build.
3. Press the upload button. The page then shows what it took, and names every line it did not know.

Single values can be changed on the page later. An app from before this feature ignores all of it.

Never put a key or a password there: the server does not keep them, and everybody in the office can read what you upload.
