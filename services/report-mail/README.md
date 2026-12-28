# Reports by email

A Cloudflare Email Worker for `report@ngale.app`, so that people can report problems without a GitHub
account. Report a Problem and Request a Feature, in the app's Help menu, can begin such an email.

- Every message is forwarded to `FORWARD_TO`, first of all. Answer people from there: they can't see
  comments on GitHub.
- If the subject begins as the app has it (`Nightingale problem:` or `Nightingale request:`), it also
  becomes an issue here, with the label `from email` and `bug` or `enhancement`.
- Issues are public, so they have no sender, email addresses, signature after `-- `, pictures or links
  that work. Attached files are only in the email, and the issue says that there may be some. A name at
  the end without `-- ` before it does get in: edit the issue then, and delete the old version from its
  history.
- After 20 issues in 24 hours (`MOST_A_DAY`), mail is only forwarded.

## Setting it up

1. In the Cloudflare dashboard, for ngale.app: turn on **Email Routing**. It changes the domain's MX
   records, so mail that the domain already gets some other way would stop.
2. Under **Destination addresses**, add the address that reports go to, and confirm it from there.
3. On GitHub, make a **fine-grained token** for only `AMNS/nightingale-flutter`, with **Issues: Read and
   write** and nothing else. AMNS is the owner to choose. It expires, so note when.
4. Here, on your computer:

   ```sh
   cd services/report-mail
   npm ci
   npx wrangler@4 login
   npm run deploy
   npx wrangler@4 secret put FORWARD_TO      # the address of step 2
   npx wrangler@4 secret put GITHUB_TOKEN    # the token of step 3
   ```

   The last two ask for the values, so that they are neither in a file nor in the shell's history.
5. Under **Routing rules**, make `report@ngale.app` with the action **Send to a Worker**:
   `nightingale-report-mail`.
6. Send a report from the Help menu, from another address than that of step 2. It should arrive there,
   and be an issue. If it isn't, `npx wrangler@4 tail` says why while you send another.

`npm test` tries it without Cloudflare or GitHub, and CI does so too. Nothing deploys it by itself: after
a change, `npm run deploy` again.
