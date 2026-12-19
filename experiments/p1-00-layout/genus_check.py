# SPDX-License-Identifier: Apache-2.0
import numpy as np
TAU = 2*np.pi
def f(x,y,z):
    X,Y,Z = TAU*x, TAU*y, TAU*z
    return np.sin(X)*np.cos(Y)+np.sin(Y)*np.cos(Z)+np.sin(Z)*np.cos(X)
for N in (24, 32, 48, 64, 96):
    t = np.arange(N)/N
    X,Y,Z = np.meshgrid(t,t,t, indexing="ij")
    neg = f(X,Y,Z) < 0          # cube (i,j,k) = [i,i+1]x[j,j+1]x[k,k+1]
    # V: grid point (i,j,k) touches cubes (i-di,j-dj,k-dk), di,dj,dk in {0,1}
    anyneg = np.zeros((N,N,N), bool); allneg = np.ones((N,N,N), bool)
    for di in (0,1):
        for dj in (0,1):
            for dk in (0,1):
                s = np.roll(neg, shift=(di,dj,dk), axis=(0,1,2))
                anyneg |= s; allneg &= s
    V = int((anyneg & ~allneg).sum())
    # E along axis a: edge from grid point (i,j,k) to +e_a; cubes around: 4 shifts with no offset along a
    E = 0
    for a in range(3):
        c = []
        for d1 in (0,1):
            for d2 in (0,1):
                sh = [0,0,0]
                sh[(a+1)%3] = d1
                sh[(a+2)%3] = d2
                c.append(np.roll(neg, shift=tuple(sh), axis=(0,1,2)))
        anyc = c[0]|c[1]|c[2]|c[3]; allc = c[0]&c[1]&c[2]&c[3]
        E += int((anyc & ~allc).sum())
    # F: square face between cube (i,j,k) and neighbor in +e_a
    F = sum(int((neg != np.roll(neg, -1, axis=a)).sum()) for a in range(3))
    chi = V - E + F
    g = (2 - chi)/2
    print(f"N={N}: V={V} E={E} F={F} chi={chi} genus={g}")
