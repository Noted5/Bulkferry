# 0019: Links, phones, pauses and several servers in the app

**Status:** decided with the third round of ideas

## Several servers

- Every server has its own connection, key and list of offers. A server that does not answer never holds up another one.
- The app remembers the server of the last link and suggests it. There is no "main server" to set.
- The same address once more takes the place of the old connection, because the same server twice is only confusing.
- If the key is missing on the computer, the server stays in the list and says so.

## My links

- The app asks the servers for the list only while somebody looks at it, every 5 seconds. Nothing is kept on the computer.
- An answer comes only after the server has done what was asked. So the list never shows something that did not happen.
- Withdrawing needs no question, because it can be undone for a day.

## Files from phones

- **Nobody is asked before they arrive.** Whoever makes a link for receiving has said yes already. The app remembers the links that it made, and asks about everything else, whatever the server says. The files go into a folder with the title of the link and never replace anything, unless the settings say so.
- Only a connected computer can make such a link, and only for itself. An API key or a person cannot send files to somebody else's computer this way.
- The files are loaded when everything is on the server. A half upload never appears on the computer.
- **The server keeps them until the computer has them, and one day longer.** So a computer that is off loses nothing, and a mistake can be repaired.
- If the computer is removed from the account, the link goes on, and the files stay on the server.

## Download alerts

- One alert for each link in ten minutes. A visitor who loads fifty files one by one is one piece of news.
- The server writes down only which link it was and when, for 7 days, and only if the owner has a connected computer. Nothing about the visitor.
- Alerts have no sound, because they can come all day.

## Pause and order

- **Only the side that sends can pause.** The other side can cancel.
- The connection stays open and a few bytes now and then keep it alive. Closing it would be simpler, but everything on its way would be sent again, up to 32 MB for each pause.
- This works with every version on the other side, because it only uses what they answer already.
- The order is one choice, "Send this one first", not a list to sort. Everything else waits until that one is through, and goes on by itself.
- A server gives up an upload when nothing has arrived for a day. While the app runs, the open part counts, so a pause can be longer. If the computer is off for more than a day, the upload has to start again.
