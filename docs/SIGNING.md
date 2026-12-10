# Code-signing the Windows release

Windows shows **"Windows protected your PC" / "Unknown publisher"** for programs that aren't code-signed. Signing attaches a certificate that proves who published the file and that it hasn't been modified since.

Two facts to know first:

- **A certificate is tied to a verified real identity.** You have to obtain it yourself; nobody can do that step for you.
- **Signing doesn't make the SmartScreen warning disappear instantly.** SmartScreen also uses *reputation*. A signed app shows **your name** as the publisher instead of "Unknown publisher", and the warning fades as more people download and run it, typically within days to weeks. Signing every release with the same identity is what builds that reputation.

The release workflow (`.github/workflows/release.yml`) is already wired for option 1. It signs `hearsay.exe`, `hearsayw.exe` and the installer as soon as you add six settings to the repo.

---

## Option 1 (recommended): Azure Artifact Signing, about $10/month

Microsoft's own signing service, formerly called *Trusted Signing*.

- The certificate is issued in your name, and Microsoft keeps the key in the cloud, so there's no USB token to manage.
- Basic tier: **$9.99/month** for 5,000 signatures.
- Individuals must be in the **US or Canada**. Organizations can also be in the EU or UK.

### 1. Create the signing account (Azure portal, about 15 minutes)

1. Sign in at <https://portal.azure.com> and create a **pay-as-you-go subscription** if you don't have one. This needs a credit card.
2. Register the signing provider for the subscription: **Subscriptions** → your subscription → **Resource providers** → search `Microsoft.CodeSigning` → **Register**.
3. Search the portal for **Artifact Signing** (or *Trusted Signing*), then **Create**:
   - Resource group: new, e.g. `hearsay-signing`.
   - Account name: e.g. `hearsay-signing`.
   - Region: e.g. **East US**. Note the region's endpoint; East US is `https://eus.codesigning.azure.net/`.
   - Pricing: **Basic**.

### 2. Verify your identity (a few days)

1. On the signing account, open **Access control (IAM)** and give **yourself** the role **Artifact Signing Identity Verifier**.
2. Open **Identity validations → New → Individual** (or Organization), with **Public** trust.
3. Enter your legal name and address, then complete the ID check. Microsoft walks you through verifying a government ID, using the **Microsoft Authenticator** app.
4. Wait for the status to become **Completed**. This usually takes a few business days.

### 3. Create a certificate profile

On the signing account, open **Certificate profiles → Create → Public Trust**. Name it (e.g. `hearsay-public`) and select your completed identity validation. Your certificate's subject will be your verified name, e.g. `CN=Christian Gouldy`.

### 4. Let GitHub Actions sign without storing a password (OIDC)

1. In the portal, go to **Microsoft Entra ID → App registrations → New registration**. Name it `hearsay-github-signing` and keep the defaults.
2. Open the new app → **Certificates & secrets → Federated credentials → Add credential**:
   - Scenario: **GitHub Actions deploying Azure resources**
   - Organization: `Gouldy-C`, Repository: `hearsay`
   - Entity type: **Environment**, Environment name: `release`
3. Go back to the **signing account → Access control (IAM) → Add role assignment**. Choose role **Artifact Signing Certificate Profile Signer** and assign it to the `hearsay-github-signing` app.
4. Note these values from the app's **Overview**:
   - **Application (client) ID**
   - **Directory (tenant) ID**

   And from your subscription:
   - **Subscription ID**

### 5. Add the settings to the GitHub repo

Go to GitHub: **Settings → Secrets and variables → Actions → Variables → New repository variable**. None of these are passwords, so variables are fine.

| Variable | Example |
|----------|---------|
| `AZURE_CLIENT_ID` | the Application (client) ID |
| `AZURE_TENANT_ID` | the Directory (tenant) ID |
| `AZURE_SUBSCRIPTION_ID` | your subscription ID |
| `SIGNING_ENDPOINT` | `https://eus.codesigning.azure.net/` |
| `SIGNING_ACCOUNT` | `hearsay-signing` |
| `SIGNING_PROFILE` | `hearsay-public` |

### 6. Release

```sh
# bump `version` in Cargo.toml, commit, then:
git tag v0.1.2 && git push origin v0.1.2
```

The **Release** workflow builds everything and signs the programs and the installer with your certificate. It then publishes the release. To check a download, run this in PowerShell:

```powershell
Get-AuthenticodeSignature .\hearsay-windows-x64-setup.exe | Format-List Status, SignerCertificate
```

`Status` should be `Valid` and the signer should be your name. You can also right-click the file → **Properties → Digital Signatures**.

### Signing on your own PC (optional)

`scripts\dist-windows.ps1` signs everything when `HEARSAY_SIGN_COMMAND` is set to a signing command line, with `$f` standing for the file. With Microsoft's signing client tools installed (see *"Set up signing integrations"* in the Artifact Signing docs):

```powershell
$env:HEARSAY_SIGN_COMMAND = 'signtool.exe sign /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /dlib "C:\path\to\Azure.CodeSigning.Dlib.dll" /dmdf "C:\path\to\metadata.json" $f'
powershell -ExecutionPolicy Bypass -File scripts\dist-windows.ps1
```

`metadata.json` contains `{ "Endpoint": "...", "CodeSigningAccountName": "...", "CertificateProfileName": "..." }`. Sign in first with `az login`.

---

## Option 2: SignPath Foundation (free for open source)

- [SignPath Foundation](https://signpath.org) signs qualifying open-source projects for free.
- The publisher shown is **"SignPath Foundation"**, not your name.

Requirements include:
- an OSI-approved license (Hearsay's GPL-3.0 qualifies);
- releases built by CI (already true);
- MFA on your accounts;
- manual approval of each release;
- a "Code signing policy" section in the README.

They review applications at <https://signpath.org/apply>. If you're approved, replace the two Azure steps in `release.yml` with SignPath's GitHub action.

## Option 3: A traditional certificate (about $200–500/year)

- An OV code-signing certificate from a certificate authority such as SSL.com, Sectigo or DigiCert.
- Since 2023 the key must live on a hardware token or in the authority's cloud signer. That makes signing from GitHub Actions more awkward than with option 1.
- Works in any country.

## Option 4: Microsoft Store (free)

- Individual developer accounts are free, and the Store signs apps itself, so Store installs never show SmartScreen warnings.
- It requires packaging Hearsay as MSIX, which is a bigger change.
