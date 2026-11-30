// SPDX-License-Identifier: LicenseRef-Proprietary
#include <stdio.h>
#include <string.h>
#include <openssl/ts.h>

// One bounded DER token on stdin. Only the caller's TSA anchors may establish trust.
int main(int argc, char **argv) {
    if (argc != 3 || argv[1][0] != '/' || strlen(argv[2]) != 64)
        return 1;

    TS_VERIFY_CTX *ctx = TS_VERIFY_CTX_new();
    X509_STORE *store = X509_STORE_new();
    long length = 0;
    unsigned char *imprint = OPENSSL_hexstr2buf(argv[2], &length);
    PKCS7 *token = NULL;
    TS_TST_INFO *info = NULL;
    BIO *out = NULL;
    int result = 1;
    if (!ctx || !store || !imprint || length != 32)
        goto done;
    X509_VERIFY_PARAM_set_auth_level(X509_STORE_get0_param(store), 2);
    if (!X509_STORE_load_file(store, argv[1]))
        goto done;

    // These OpenSSL 3.0 setters transfer ownership to the verification context.
    TS_VERIFY_CTX_set_store(ctx, store);
    store = NULL;
    TS_VERIFY_CTX_set_imprint(ctx, imprint, length);
    imprint = NULL;
    TS_VERIFY_CTX_set_flags(ctx, TS_VFY_VERSION | TS_VFY_SIGNER | TS_VFY_SIGNATURE | TS_VFY_IMPRINT);

    token = d2i_PKCS7_fp(stdin, NULL);
    if (!token || fgetc(stdin) != EOF || ferror(stdin) || TS_RESP_verify_token(ctx, token) != 1)
        goto done;
    info = PKCS7_to_TS_TST_INFO(token);
    if (!info)
        goto done;
    const X509_ALGOR *algorithm = TS_MSG_IMPRINT_get_algo(TS_TST_INFO_get_msg_imprint(info));
    const ASN1_OBJECT *oid = NULL;
    X509_ALGOR_get0(&oid, NULL, NULL, algorithm);
    if (OBJ_obj2nid(oid) != NID_sha256)
        goto done;

    out = BIO_new_fp(stdout, BIO_NOCLOSE);
    if (out && TS_TST_INFO_print_bio(out, info) == 1 && fflush(stdout) == 0)
        result = 0;
done:
    BIO_free(out);
    TS_TST_INFO_free(info);
    PKCS7_free(token);
    OPENSSL_free(imprint);
    X509_STORE_free(store);
    TS_VERIFY_CTX_free(ctx);
    return result;
}
