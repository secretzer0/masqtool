use rcgen::{
    BasicConstraints, Certificate, CertificateParams, CertificateSigningRequestParams, DnType,
    ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose, SanType,
};

#[derive(Clone)]
pub struct Ca {
    pub cert_pem: String,
    pub key_pem: String,
}

pub struct Leaf {
    pub cert_pem: String,
    pub key_pem: String,
}

pub fn new_ca() -> anyhow::Result<Ca> {
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(Vec::<String>::new())?;
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, "masq-ca");
    params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let cert = params.self_signed(&key)?;
    Ok(Ca {
        cert_pem: cert.pem(),
        key_pem: key.serialize_pem(),
    })
}

fn ca_material(ca: &Ca) -> anyhow::Result<(Certificate, KeyPair)> {
    let key = KeyPair::from_pem(&ca.key_pem)?;
    let params = CertificateParams::from_ca_cert_pem(&ca.cert_pem)?;
    let cert = params.self_signed(&key)?;
    Ok((cert, key))
}

fn leaf(ca: &Ca, name: &str, eku: ExtendedKeyUsagePurpose) -> anyhow::Result<Leaf> {
    let (ca_cert, ca_key) = ca_material(ca)?;
    let key = KeyPair::generate()?;
    let mut params = CertificateParams::new(vec![name.to_string()])?;
    params.distinguished_name.push(DnType::CommonName, name);
    params.subject_alt_names = vec![SanType::DnsName(name.try_into()?)];
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![eku];
    let cert = params.signed_by(&key, &ca_cert, &ca_key)?;
    Ok(Leaf {
        cert_pem: cert.pem(),
        key_pem: key.serialize_pem(),
    })
}

pub fn server_cert(ca: &Ca, name: &str) -> anyhow::Result<Leaf> {
    leaf(ca, name, ExtendedKeyUsagePurpose::ServerAuth)
}

pub fn client_cert(ca: &Ca, name: &str) -> anyhow::Result<Leaf> {
    leaf(ca, name, ExtendedKeyUsagePurpose::ClientAuth)
}

pub fn sign_csr(ca: &Ca, csr_pem: &str) -> anyhow::Result<String> {
    let (ca_cert, ca_key) = ca_material(ca)?;
    let csr = CertificateSigningRequestParams::from_pem(csr_pem)?;
    let cert = csr.signed_by(&ca_cert, &ca_key)?;
    Ok(cert.pem())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ca_signs_leaves() {
        let ca = new_ca().unwrap();
        assert!(ca.cert_pem.contains("BEGIN CERTIFICATE"));
        let s = server_cert(&ca, "masqtoold").unwrap();
        assert!(s.cert_pem.contains("BEGIN CERTIFICATE"));
        assert!(s.key_pem.contains("PRIVATE KEY"));
        let c = client_cert(&ca, "edge1").unwrap();
        assert!(c.cert_pem.contains("BEGIN CERTIFICATE"));
    }
}
