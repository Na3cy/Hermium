# Git guide for beginners

New to Git and GitHub? This page is all you need to change something in Hermium.
You can't break the app by accident: `main` is protected, so nothing gets in without
passing the automatic checks and being approved by someone else.

## The words

| Word         | What it means                                                        |
| ------------ | -------------------------------------------------------------------- |
| Repository   | The project folder, with its full history                            |
| `main`       | The official version of the project                                  |
| Branch       | Your own copy to work in, separate from `main`                       |
| Commit       | A saved step, with a short note about what you changed               |
| Push         | Upload your commits to GitHub                                        |
| Pull         | Download the newest changes from GitHub                              |
| Pull request | Asking for your branch to be added to `main`, so others can check it |
| Issue        | A task, bug or idea on GitHub                                        |

## The easy way: GitHub Desktop

**First time only**

1. Install [GitHub Desktop](https://desktop.github.com) and sign in.
2. Choose **File > Clone repository**, pick `Novoah/Hermium` and click **Clone**.

**Every time you change something**

1. Pick an [issue](https://github.com/Novoah/Hermium/issues) and comment that you're on it,
   so two people don't do the same job.
2. Switch to `main`, then click **Fetch origin**. If the button changes to **Pull origin**, click it again.
3. Choose **Branch > New branch** and give it a short name, for example `feat/app-icon` or `fix/readme-typo`.
4. Make your change and save the files.
5. Back in GitHub Desktop, write a short note in the **Summary** box, for example "Add app icon".
   Then click **Commit**.
6. Click **Publish branch** (it says **Push origin** after the first time).
7. Click **Create Pull Request**. Your browser opens: fill in the form and create it.
8. Wait for the check to turn green and for someone else to approve.
9. Click **Squash and merge**, then **Delete branch**. Done!

To change something after opening the pull request, just commit and push again on the same branch.
The pull request updates itself.

## The same thing in a terminal

```
git switch main
git pull
git switch -c feat/app-icon
```

Make your change, then:

```
git add .
git commit -m "Add app icon"
git push -u origin feat/app-icon
```

Open the link Git prints to create the pull request.

## Reviewing someone else's pull request

1. Open it on GitHub and read the description.
2. Click **Files changed**. Not sure about something? Click the **+** next to that line and ask.
3. If it changes the app, try it on your PC when you can.
4. Submit your review: **Approve** if it's good, or **Request changes** if something must be fixed.

You can't approve your own pull request. If new changes arrive after you approved, look again.

## When something goes wrong

- **The check is red:** click **Details** next to it to see which step failed. If it's the formatting
  step, run `cargo fmt --all`, then commit and push again.
- **Your push to `main` was refused:** that's the protection working. Make a branch and push that instead.
- **"This branch has conflicts":** two people changed the same lines. Ask for help before clicking anything.
- **You committed a password or key:** tell the others right away and change it. Deleting the file
  isn't enough, because Git remembers old versions.
- **You're stuck:** ask in the issue or pull request. Don't use commands with `--force` or `--hard`
  from the internet: they can delete your work.
