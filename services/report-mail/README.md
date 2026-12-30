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

In this order, as each step needs the ones before. None of it needs this to be in `main`, only the
branch on your computer.

1. **The domain.** In the Cloudflare dashboard: Compute > Email Service > Email Routing > **Onboard
   Domain**, `ngale.app`, and accept the records that it adds. They are only for mail, and the site
   stays as it is. If the domain has MX records of another mail service, it refuses: that mail would
   stop. Don't make a routing rule there. Step 4 does.
2. **Where reports go.** In the same place, under **Destination Addresses**, add a mailbox that you
   have already, not one at `ngale.app`. Click the link in the email that comes.
3. **A token.** On GitHub: Settings > Developer settings > **Fine-grained tokens**. Resource owner
   AMNS, only the repository `nightingale-flutter`, and **Issues: Read and write**. If AMNS isn't
   offered, allow these tokens in its settings, under Personal access tokens. It expires, so note when.
4. **The Worker**, on your computer:

   ```sh
   cd services/report-mail
   npm ci
   npx wrangler@4 login
   npm run deploy
   npx wrangler@4 secret put FORWARD_TO      # the address of step 2
   npx wrangler@4 secret put GITHUB_TOKEN    # the token of step 3
   ```

   `deploy` also makes the rule that sends `report@ngale.app` here. The secrets come after it, since
   they belong to a Worker that is there. Both commands ask for the value, so that it is neither in a
   file nor in the shell's history.
5. **Try it.** From another address than that of step 2, write to `report@ngale.app` with the subject
   `Nightingale problem: a test`. It should arrive, and be an issue. If not, `npx wrangler@4 tail` says
   why while you send another.

Only then merge the button in the app that uses it.

`npm test` tries it without Cloudflare or GitHub, and CI does so too. Nothing deploys it by itself: after
a change, `npm run deploy` again.
