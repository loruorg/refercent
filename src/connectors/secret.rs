use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, AeadCore, OsRng, Payload},
};
use uuid::Uuid;

use crate::Error;

pub(crate) fn seal(key: &[u8; 32], id: Uuid, bytes: &[u8]) -> Result<Vec<u8>, Error> {
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);
    let cipher = XChaCha20Poly1305::new(key.into());
    let sealed = cipher
        .encrypt(
            &nonce,
            Payload {
                msg: bytes,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| Error::internal("Could not store the secret. Try again."))?;
    let mut blob = nonce.to_vec();
    blob.extend(sealed);
    Ok(blob)
}

pub(crate) fn unseal(key: &[u8; 32], id: Uuid, blob: &[u8]) -> Result<Vec<u8>, Error> {
    let error = || Error::internal("Could not read the secret. Check the server encryption key.");
    let (nonce, msg) = blob.split_at_checked(24).ok_or_else(error)?;
    XChaCha20Poly1305::new(key.into())
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg,
                aad: id.as_bytes(),
            },
        )
        .map_err(|_| error())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_values_are_bound_to_their_rows() {
        let key = [0; 32];
        let id = Uuid::now_v7();
        let mut encrypted = seal(&key, id, b"test").unwrap();
        assert_eq!(unseal(&key, id, &encrypted).unwrap(), b"test");
        assert!(unseal(&key, Uuid::now_v7(), &encrypted).is_err());
        assert!(unseal(&key, id, &encrypted[..2]).is_err());
        encrypted[25] ^= 1;
        assert!(unseal(&key, id, &encrypted).is_err());
    }
}
