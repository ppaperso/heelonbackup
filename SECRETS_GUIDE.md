# HeelonBackup - Secrets and Configuration Security Guide

## 🔒 Best Practices for Secure Configuration

For SSH keys and other sensitive backup sources, use
[sealed sources](docs/configuration.md#sealed-sources) and follow the
[setup and recovery procedure](docs/user_guide.md#sealing-sensitive-sources).
The seal passphrase comes from the session keyring or
`HEELONBACKUP_SEAL_PASSPHRASE`, independently of the SMB password. Keep an
offline recovery copy; never print keyring lookup output or pass a secret in
command arguments. Only ciphertext is staged, and failure blocks backup before
NAS access. Use the console's **Seal sensitive sources → Store/replace recovery
passphrase in keyring**, or `heelonbackup seal --set-passphrase`, for masked
setup without shell variables. Replacing the keyring entry does not re-encrypt
old archives; retain their original passphrase. A seal-passphrase environment
override still wins.

HeelonBackup provides several ways to provide the SMB password securely.
**Never commit credentials to git. The password is never stored in the
configuration file: the `smb.password` key is rejected at load.**

**Password resolution order:** the console uses its session password first
(memory only, forgotten at exit). In an interactive terminal, an enabled
keyring is checked before a masked prompt. In non-interactive runs,
`HEELONBACKUP_SMB_PASSWORD` takes precedence over the enabled keyring.

## SMB session keyring

Install `secret-tool`, unlock the session keyring, and store the password with
its masked prompt:

```bash
secret-tool store --label="HeelonBackup SMB" application heelonbackup purpose smb
```

Set `"keyring": true` in the `smb` section of the desired configuration. The
entry is generic, not tied to a server or username: enable it only for the
intended account and NAS. If no entry exists, the normal prompt or
non-interactive fallback is used. A lookup error or timeout is reported.
The keyring may not be available in cron or a locked desktop session.
Never print the result of `secret-tool lookup`.

---

## 📁 Configuration file: everything except the password

`~/.config/heelonbackup/config.json` (dev: `.heelonbackup/config.json`) holds
the connection settings — `url`, `username`, `workgroup`, `timeout`,
`encrypt`, `keyring` — and the backup settings. It never holds the password:
the `smb.password` key is rejected with a clear error. Edit it with
`heelonbackup config edit`; it is written with mode 600.

```json
{
  "smb": {
    "url": "smb://192.168.1.100/backup",
    "username": "your_username",
    "keyring": true,
    "workgroup": "WORKGROUP",
    "encrypt": true
  }
}
```

---

## 📁 Environment variable (non-interactive runs only)

In scripts, cron or `sudo` without a tty, provide the password with
`HEELONBACKUP_SMB_PASSWORD` (set and not empty). In an interactive terminal
this variable is ignored: the password is asked with a masked prompt.

```bash
# Non-interactive run (script, cron)
HEELONBACKUP_SMB_PASSWORD="your_password" heelonbackup backup
```

See `.env.example` for the variables HeelonBackup actually reads
(`HEELONBACKUP_SMB_PASSWORD`, `HEELONBACKUP_SEAL_PASSPHRASE`,
`HEELONBACKUP_ENV`, `HEELONBACKUP_DEV_ROOT`). Connection settings such as
`HEELONBACKUP_SMB_URL` or `HEELONBACKUP_SMB_USERNAME` do not exist: they
belong in the configuration file.

### Environment Variable Security Notes

- ✅ `.env` is in `.gitignore` - it will **never** be committed
- ✅ Environment variables are not logged or displayed
- ✅ Variables are only available for the current session
- ⚠️ Anyone who can read your shell history or `/proc/<pid>/environ` can read
  an exported password: prefer the keyring or the prompt when possible

---

## 🛡️ Security Checklist

### Before Committing

- [ ] Run `git status` to check for uncommitted files
- [ ] Ensure `.env` is NOT in the output
- [ ] Verify `.gitignore` includes `.env` and `.heelonbackup/`

### File Permissions

```bash
# Check permissions
ls -la ~/.config/heelonbackup/

# Set secure permissions
chmod 600 ~/.config/heelonbackup/config.json
chmod 700 ~/.config/heelonbackup/
```

### Never Do

- ❌ Commit `.env` files
- ❌ Hardcode credentials in source code
- ❌ Store passwords in configuration files (`smb.password` is rejected)
- ❌ Pass a secret as a command argument

---

## 🧪 Testing Your Configuration

### Test SMB connection manually

```bash
# Using smbclient directly
smbclient //192.168.1.100/backup -U your_username

# With password from environment
PASSWD=your_password smbclient //192.168.1.100/backup -U your_username -c "ls"
```

### Test HeelonBackup connection

```bash
# Interactive: the password is asked with a masked prompt
heelonbackup config check

# Non-interactive: provide the password through the environment
HEELONBACKUP_SMB_PASSWORD="your_password" heelonbackup config check
```

---

## 📝 Example: Full Setup for Your NAS (192.168.1.100)

### Step 1: Create the configuration

```bash
heelonbackup config init
```

### Step 2: Edit the connection settings

```bash
heelonbackup config edit
```

Set `smb.url` to `smb://192.168.1.100/backup` and `smb.username` to your NAS
account. Optionally set `"keyring": true` to use the session keyring.

### Step 3: Check the configuration

```bash
heelonbackup config check
```

### Step 4: Run your first backup

```bash
heelonbackup backup --dry-run  # Test without transferring
heelonbackup backup             # Real backup (password asked masked)
```

For a cron job, provide the password through the environment instead:

```bash
HEELONBACKUP_SMB_PASSWORD="your_password" heelonbackup backup
```

---

## 🔄 Managing Multiple NAS Configurations

Use separate configuration files with the global `--config` flag; each file
holds its own `url` and `username`:

```bash
heelonbackup --config ~/.config/heelonbackup/work.json backup
heelonbackup --config ~/.config/heelonbackup/home.json backup
```

The password comes from the masked prompt, the session keyring (a generic
entry — enable it only for the intended account and NAS), or
`HEELONBACKUP_SMB_PASSWORD` per invocation for non-interactive runs.

---

## 💡 Pro Tips

1. **Use a password manager** to generate and store strong passwords
2. **Enable SMB encryption** (`encrypt: true`) for secure transfers
3. **Use wired connection** (Ethernet) instead of Wi-Fi for better performance
4. **Regularly update** your NAS firmware and smbclient package
5. **Test your backups** with `heelonbackup verify`

---

## 🚨 What If My Password Is Compromised?

1. **Immediately change** your NAS password
2. **Rotate** any other credentials that might have been exposed
3. **Update** the keyring entry or your scripts accordingly
4. **Audit** your backup logs for unauthorized access
5. **Review** file permissions on your configuration files

---

## 📚 See Also

- [User Guide](docs/user_guide.md) - Complete user documentation
- [Configuration Reference](docs/configuration.md) - All configuration options
- [Security Policy](SECURITY.md) - Security policies and procedures
