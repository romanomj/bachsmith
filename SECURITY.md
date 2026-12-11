# Security

## Don't commit secrets

This is a public repository. Never commit API keys, tokens, passwords, credentials, private keys, or `.env` files. Pre-commit hooks and a CI secret scan help catch mistakes, but they are not a guarantee.

If a secret is committed, tell the maintainer right away so it can be rotated. Don't try to rewrite published history on your own.

## Reporting a vulnerability

Please report security issues privately through GitHub's private vulnerability reporting: open the **Security** tab of this repository and choose **Report a vulnerability**. Don't open a public issue for a security problem.
