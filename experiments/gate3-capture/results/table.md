| Capture | When | Readable (letters: H history, K retained pre-key replay, S live state, G hand-over replay) | Not readable |
| --- | --- | --- | --- |
| P1 | d2 | PK1 (HK), a1 (K), b1 (H), a2 (H), b2 (H), a4 (S), g1 (GH), g2 (GH), g3 (GS), h1 (H), h2 (S), PKd (K), m1 (G), m2 (G) | a3, f1, e1, PKc, n1, n2, r1, c1 |
| P1b | d4-1ms | PK1 (HK), a1 (K), b1 (H), a2 (H), b2 (H), a4 (H), g1 (GH), g2 (GH), g3 (GH), h1 (H), h2 (H), PKd (K), m1 (G), m2 (G) | a3, f1, e1, PKc, n1, n2, r1, c1 |
| P2 | d4 | PK1 (H), b1 (H), a2 (H), b2 (H), a4 (H), g1 (H), g2 (H), g3 (H), h1 (H), h2 (H), PKd (K), m1 (G), m2 (G) | a1, a3, f1, e1, PKc, n1, n2, r1, c1 |
| P3 | d5 | PKd (K), m1 (G), m2 (G) | PK1, a1, b1, a2, a3, b2, a4, g1, g2, g3, h1, h2, f1, e1, PKc, n1, n2, r1, c1 |
| P5 | d8 | PKd (K), m1 (GH), m2 (GS), f1 (H), e1 (H) | PK1, a1, b1, a2, a3, b2, a4, g1, g2, g3, h1, h2, PKc, n1, n2, r1, c1 |
| P6 | d13 | m1 (H), m2 (H), f1 (H), e1 (H), PKc (K), n1 (GH), n2 (GS), r1 (H), c1 (H) | PK1, a1, b1, a2, a3, b2, a4, g1, g2, g3, h1, h2, PKd |
| P7 | d40-1ms | m1 (H), m2 (H), f1 (H), e1 (H), PKc (K), n1 (GH), n2 (GH), r1 (H), c1 (H) | PK1, a1, b1, a2, a3, b2, a4, g1, g2, g3, h1, h2, PKd |
| P8 | d40 | m1 (H), m2 (H), f1 (H), e1 (H), n1 (H), n2 (H), r1 (H), c1 (H) | PK1, a1, b1, a2, a3, b2, a4, g1, g2, g3, h1, h2, PKd, PKc |
| P9 | d42 | nothing | PK1, a1, b1, a2, a3, b2, a4, g1, g2, g3, h1, h2, PKd, m1, m2, f1, e1, PKc, n1, n2, r1, c1 |
