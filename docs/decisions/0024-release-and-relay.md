# 0024: The first release

**Status:** decided while building M8, 28 December 2026

## GitHub builds, a person publishes

A tag builds everything on GitHub from the public source code. The result is a draft that nobody sees until the owner publishes it. SignPath asks for exactly this before it signs anything, and it needs none of the owner's computers. The steps are in [Make a release](../releasing.md).

The image of the server gets only its version number at first. `latest` moves when the release is published, so a server never gets something that nobody has looked at.

## One compose file for both

`docker/compose.yml` names the published image and also how to build it. `docker compose up -d` loads the image, and `docker compose up -d --build` builds it from the source code. A second file only for building would have to be kept the same.

## The relay shows who it is

Until now, the home server believed any computer that answered at the address of the relay. Somebody in between could have learned the secret, taken over the web address and asked for a certificate of its own.

Now `relay/cloud/setup.sh` makes a certificate that is only for this relay, and prints it next to the secret. With `RELAY_CERT` in `.env`, the home server talks only to the relay that has it. Without that line, everything works as before, so a relay that runs already does not stop. The guide recommends to add it.

## English only

More languages (F53) come with version 1.1, decided by the owner. All words of the website are in one file already.
