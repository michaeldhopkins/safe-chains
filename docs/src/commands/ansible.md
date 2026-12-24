# Ansible

### `ansible-config`
<p class="cmd-url"><a href="https://docs.ansible.com/ansible/latest/cli/ansible-config.html">https://docs.ansible.com/ansible/latest/cli/ansible-config.html</a></p>

- **dump**: Flags: --help, --only-changed, -h
- **list**: Flags: --help, -h
- **view**: Flags: --help, -h
- Allowed standalone flags: --help, --version, -h

### `ansible-doc`
<p class="cmd-url"><a href="https://docs.ansible.com/ansible/latest/cli/ansible-doc.html">https://docs.ansible.com/ansible/latest/cli/ansible-doc.html</a></p>

- Allowed standalone flags: --help, --json, --list, --metadata-dump, --version, -F, -h, -j, -l
- Allowed valued flags: --module-path, --type, -M, -t
- Bare invocation allowed

### `ansible-galaxy`
<p class="cmd-url"><a href="https://docs.ansible.com/ansible/latest/cli/ansible-galaxy.html">https://docs.ansible.com/ansible/latest/cli/ansible-galaxy.html</a></p>

- **info**: Flags: --help, -h
- **list**: Flags: --help, -h
- **search**: Flags: --help, -h. Valued: --author, --galaxy-tags, --platforms
- Allowed standalone flags: --help, --version, -h

### `ansible-inventory`
<p class="cmd-url"><a href="https://docs.ansible.com/ansible/latest/cli/ansible-inventory.html">https://docs.ansible.com/ansible/latest/cli/ansible-inventory.html</a></p>

- **--graph**: Flags: --help, --vars, -h. Valued: --inventory, --limit, -i, -l
- **--host**: Flags: --help, -h. Valued: --inventory, -i
- **--list**: Flags: --help, --yaml, --toml, --export, -h, -y. Valued: --inventory, --limit, -i, -l
- Allowed standalone flags: --help, --version, -h

**Examples:**

- `ansible-inventory --list -i ./inventory/hosts.yml`

### `ansible-playbook`
<p class="cmd-url"><a href="https://docs.ansible.com/ansible/latest/cli/ansible-playbook.html">https://docs.ansible.com/ansible/latest/cli/ansible-playbook.html</a></p>

- Requires --list-hosts, --list-tasks, --list-tags, --syntax-check.
- Allowed standalone flags: --check, --help, --list-hosts, --list-tags, --list-tasks, --syntax-check, --version, -C, -h
- Allowed valued flags: --connection, --extra-vars, --inventory, --limit, --tags, --skip-tags, -c, -e, -i, -l, -t

**Examples:**

- `ansible-playbook --syntax-check site.yml -i ./inventory/hosts.yml`
- `ansible-playbook -C --list-hosts play.yml`
- `ansible-playbook --check --list-hosts play.yml`

### `ansible-vault`
<p class="cmd-url"><a href="https://docs.ansible.com/ansible/latest/cli/ansible-vault.html">https://docs.ansible.com/ansible/latest/cli/ansible-vault.html</a></p>

- **decrypt**
- **encrypt**: Flags: --ask-vault-pass, --ask-vault-password, --help, -h. Valued: --encrypt-vault-id, --output. Positional args accepted
- **encrypt_string**: Flags: --ask-vault-pass, --ask-vault-password, --help, --show-input, -h, -n. Valued: --encrypt-vault-id, --name, --stdin-name
- **help**: Positional args accepted
- **view**: Positional args accepted
- Allowed standalone flags: --help, --version, -h, -v

**Examples:**

- `ansible-vault encrypt --output ./group_vars/all.enc ./group_vars/all.yml`
- `ansible-vault encrypt --encrypt-vault-id dev ./a.yml`
- `ansible-vault encrypt_string --stdin-name db_pass`

### `molecule`
<p class="cmd-url"><a href="https://ansible.readthedocs.io/projects/molecule/usage/">https://ansible.readthedocs.io/projects/molecule/usage/</a></p>

- **completion**: Flags: --help, -h. Positional args accepted
- **drivers**: Flags: --help, -h. Valued: --format
- **help**: Positional args accepted
- **list**: Flags: --help, -h. Valued: --format, --scenario-name, -s
- **matrix**: Flags: --help, -h. Valued: --scenario-name, -s. Positional args accepted
- Allowed standalone flags: --help, --version, -h, -V

