# The same Linux on every computer, for `benchmarks/snapshot.py`. A new version of anything here changes the numbers, so all
# snapshots have to be taken again after that.
FROM rust:1-slim-trixie@sha256:ad7ede69a91f2774ba938f9beeb7971568f056854f269b7be7b27cfb4d72062e
RUN apt-get update && apt-get install -y --no-install-recommends clang=1:19.0-63 lld=1:19.0-63 git libc6-dbg python3 time valgrind=1:3.24.0-3 && rm -rf /var/lib/apt/lists/*
# Maps begin with a random number. Here it is always the same, so that a program needs the same number of instructions each time.
RUN echo 'int getentropy(unsigned char *to, unsigned long size) { for (unsigned long i = 0; i < size; i++) to[i] = i * 151 + 43; return 0; }' | clang -shared -fPIC -O1 -x c - -o /usr/local/lib/same.so
WORKDIR /amy
