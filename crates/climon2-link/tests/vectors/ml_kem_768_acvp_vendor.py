"""Cuts NIST's ACVP ML-KEM cases down to the ML-KEM-768 groups and writes
`ml_kem_768_acvp.txt`, the copy vendored beside this script. Run it only to
take a newer upstream commit; nothing else downloads or rewrites that file.

    python3 -I ml_kem_768_acvp_vendor.py <commit> <keyGen.json> <encapDecap.json>

The two arguments after the commit are the `internalProjection.json` files of
`gen-val/json-files/ML-KEM-keyGen-FIPS203` and `ML-KEM-encapDecap-FIPS203` in
`usnistgov/ACVP-Server` at that commit.
"""
import json, os, sys

HEADER = """\
# NIST's ACVP known answers for ML-KEM-768 (FIPS 203), all 80 cases.
#
# Source: https://github.com/usnistgov/ACVP-Server at commit
# {commit},
# gen-val/json-files/ML-KEM-keyGen-FIPS203/internalProjection.json and
# gen-val/json-files/ML-KEM-encapDecap-FIPS203/internalProjection.json,
# cut down to the ML-KEM-768 groups by ml_kem_768_acvp_vendor.py. The values
# are NIST's, unchanged; only the layout is this repository's.
#
# Licence: the NIST repository states no licence. The cases are presumably in
# the public domain as a work of the United States government; that is
# unverified.
#
# Layout: `[function case]` starts a case, where `case` is NIST's tcId.
# `name = text` is a short value. A name alone on a line is followed by its
# bytes as indented lines of hex. Names are NIST's: `d` and `z` are the two
# halves of the key seed, `ek` and `dk` the encapsulation and decapsulation
# keys, `m` the encapsulation randomness, `c` the ciphertext and `k` the
# shared secret. In a `decapsulation` case whose reason is `modified
# ciphertext`, `k` is the implicit-rejection secret.
"""
# The fields of each function's cases that the checks use, in file order.
FIELDS = {
    'keyGen': ['d', 'z', 'ek', 'dk'],
    'encapsulation': ['ek', 'm', 'c', 'k'],
    'decapsulation': ['dk', 'c', 'k', 'testPassed', 'reason'],
    'encapsulationKeyCheck': ['ek', 'testPassed', 'reason'],
    'decapsulationKeyCheck': ['dk', 'testPassed', 'reason'],
}

def entry(name, value):
    if name == 'testPassed': return f'passes = {str(value).lower()}\n'
    if name == 'reason': return f'reason = {value}\n'
    value = bytes.fromhex(value).hex()
    return name + '\n' + ''.join(f'    {value[i:i+64]}\n' for i in range(0, len(value), 64))

def cases(path):
    for group in json.load(open(path))['testGroups']:
        if group['parameterSet'] == 'ML-KEM-768':
            function = group.get('function', 'keyGen')
            for test in group['tests']:
                yield f"\n[{function} {test['tcId']}]\n" + ''.join(
                    entry(name, test[name]) for name in FIELDS[function])

if __name__ == '__main__':
    commit, key_gen, encap_decap = sys.argv[1:]
    text = HEADER.format(commit=commit) + ''.join(cases(key_gen)) + ''.join(cases(encap_decap))
    assert text.count('\n[') == 80, 'NIST publishes 80 ML-KEM-768 cases'
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'ml_kem_768_acvp.txt')
    open(path, 'w', newline='\n').write(text)
