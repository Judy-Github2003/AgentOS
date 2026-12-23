use crate::{
    bundle::{Files, MANIFEST, Result, check_sums, error, hash, json, read_file, sums},
    draft::{check_archived_draft, check_draft, identity},
};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};
use zeroize::Zeroizing;

const SIGNATURE: &str = "package.sig";
const REVIEW: &str = "review.json";
const PACKAGE: &str = "package.json";
const SCOPE: &str = "REVIEWED_DRAFT_NOT_ACTIVATED";
const DOMAIN: &[u8] = b"AgentOS ACP package v1\0";
const REQUIRED_GATES: &[Gate] = &[
    Gate::BusinessSemantics,
    Gate::Permissions,
    Gate::Idempotency,
    Gate::DataScope,
    Gate::DestructiveActions,
    Gate::IndependentVerification,
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Gate {
    BusinessSemantics,
    Permissions,
    Idempotency,
    DataScope,
    DestructiveActions,
    IndependentVerification,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
enum DecisionKind {
    Approved,
    Rejected,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Decision {
    decision: DecisionKind,
    rationale: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Review {
    reviewer: String,
    reviewed_at: String,
    draft_sha256: String,
    #[serde(deserialize_with = "unique_decisions")]
    decisions: BTreeMap<Gate, Decision>,
}

fn unique_decisions<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<BTreeMap<Gate, Decision>, D::Error> {
    struct Entries;
    impl<'de> serde::de::Visitor<'de> for Entries {
        type Value = BTreeMap<Gate, Decision>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("one decision per review gate")
        }

        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut entries: M,
        ) -> std::result::Result<Self::Value, M::Error> {
            let mut decisions = BTreeMap::new();
            while let Some((gate, decision)) = entries.next_entry()? {
                if decisions.insert(gate, decision).is_some() {
                    return Err(serde::de::Error::custom("Duplicate review gate"));
                }
            }
            Ok(decisions)
        }
    }
    deserializer.deserialize_map(Entries)
}

#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Metadata {
    format: u32,
    id: String,
    version: String,
    scope: String,
    signing_key_sha256: String,
    draft_sha256: String,
}

impl Review {
    pub fn validate(&self, draft: &Files) -> Result<()> {
        if self.reviewer.trim().is_empty()
            || self.reviewed_at.trim().is_empty()
            || self.draft_sha256 != hash(&draft[MANIFEST])
        {
            return Err(error(
                "A review must name the reviewer, time and exact draft SHA-256",
            ));
        }
        if REQUIRED_GATES.iter().any(|gate| {
            self.decisions
                .get(gate)
                .is_none_or(|decision| decision.rationale.trim().is_empty())
        }) {
            return Err(error("All six review decisions require a rationale"));
        }
        Ok(())
    }

    fn require_approval(&self, draft: &Files) -> Result<()> {
        self.validate(draft)?;
        if self
            .decisions
            .values()
            .any(|decision| matches!(decision.decision, DecisionKind::Rejected))
        {
            return Err(error("A rejected draft cannot be packaged"));
        }
        Ok(())
    }
}

pub fn record(draft: &Files, candidate: &Review) -> Result<Vec<u8>> {
    check_draft(draft)?;
    candidate.validate(draft)?;
    json(candidate)
}

pub fn load_signing_key(path: &Path) -> Result<SigningKey> {
    let encoded = Zeroizing::new(read_file(path, 512)?);
    let mut decoded = Zeroizing::new([0u8; 32]);
    hex::decode_to_slice(std::str::from_utf8(&encoded)?.trim(), decoded.as_mut())?;
    Ok(SigningKey::from_bytes(&decoded))
}

pub fn load_verifying_key(path: &Path) -> Result<VerifyingKey> {
    let encoded = read_file(path, 512)?;
    let mut decoded = [0u8; 32];
    hex::decode_to_slice(std::str::from_utf8(&encoded)?.trim(), &mut decoded)?;
    Ok(VerifyingKey::from_bytes(&decoded)?)
}

fn signature_message(sums: &[u8]) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(DOMAIN);
    digest.update(sums);
    digest.finalize().into()
}

fn metadata(draft: &Files, verifier: &VerifyingKey) -> Result<Metadata> {
    let spec = identity(draft)?;
    Ok(Metadata {
        format: 1,
        id: spec.id,
        version: spec.version,
        scope: SCOPE.into(),
        signing_key_sha256: hash(verifier.as_bytes()),
        draft_sha256: hash(&draft[MANIFEST]),
    })
}

pub fn build(draft: &Files, review: &Review, signer: &SigningKey) -> Result<Files> {
    check_draft(draft)?;
    review.require_approval(draft)?;
    let mut package: Files = draft
        .iter()
        .map(|(name, bytes)| (format!("payload/{name}"), bytes.clone()))
        .collect();
    package.insert(REVIEW.into(), json(review)?);
    package.insert(
        PACKAGE.into(),
        json(&metadata(draft, &signer.verifying_key())?)?,
    );
    let manifest = sums(&package);
    let signature = signer.sign(&signature_message(&manifest));
    package.insert(MANIFEST.into(), manifest);
    package.insert(
        SIGNATURE.into(),
        format!("{}\n", hex::encode(signature.to_bytes())).into_bytes(),
    );
    Ok(package)
}

pub fn verify(mut package: Files, key: &VerifyingKey) -> Result<()> {
    let bytes = package
        .remove(SIGNATURE)
        .ok_or_else(|| error("Missing package signature"))?;
    let signature = Signature::from_slice(&hex::decode(std::str::from_utf8(&bytes)?.trim())?)?;
    let index = package
        .get(MANIFEST)
        .ok_or_else(|| error("Missing package checksum index"))?;
    key.verify_strict(&signature_message(index), &signature)
        .map_err(|_| error("SIGNATURE_INVALID: ACP did not verify with the supplied key"))?;
    check_sums(&package, MANIFEST)?;
    let draft: Files = package
        .iter()
        .filter_map(|(name, bytes)| {
            name.strip_prefix("payload/")
                .map(|relative| (relative.to_owned(), bytes.clone()))
        })
        .collect();
    if package.len() != draft.len() + 3 {
        return Err(error("Unexpected signed package files"));
    }
    check_archived_draft(&draft)?;
    let review: Review = serde_json::from_slice(
        package
            .get(REVIEW)
            .ok_or_else(|| error("Missing signed review"))?,
    )?;
    review.require_approval(&draft)?;
    let declared: Metadata = serde_json::from_slice(
        package
            .get(PACKAGE)
            .ok_or_else(|| error("Missing signed metadata"))?,
    )?;
    if declared != metadata(&draft, key)? {
        return Err(error("Signed receipt does not match the package contents"));
    }
    Ok(())
}
