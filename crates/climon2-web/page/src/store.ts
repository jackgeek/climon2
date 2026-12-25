// Where the browser keeps its credential: one record of one IndexedDB
// database, which holds the key pair itself and not its bytes. It is the
// only thing the page keeps in the browser (spec #1300, story 121): the
// markers of versions.ts and foreign.ts each last for one reload. `keep`
// puts a key in the place of the one kept, for a pairing that is complete,
// and `drop` deletes it, for "Forget this browser" (forgetting.ts). Nothing
// else changes the record.

const DATABASE = "climon2";
const STORE = "credential";
const RECORD = "key";

/** The database, with its object store made when it is new. */
function opened(factory: IDBFactory): Promise<IDBDatabase> {
  const request = factory.open(DATABASE, 1);
  request.onupgradeneeded = () => {
    request.result.createObjectStore(STORE);
  };
  return new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
}

/** What `use` makes of the database, which is closed after it. */
async function used<T>(factory: IDBFactory, use: (database: IDBDatabase) => Promise<T>) {
  const database = await opened(factory);
  try {
    return await use(database);
  } finally {
    database.close();
  }
}

/** The key pair that the browser kept, if it kept one. */
export function kept(factory: IDBFactory): Promise<CryptoKeyPair | undefined> {
  return used(factory, (database) => {
    const request = database.transaction(STORE, "readonly").objectStore(STORE).get(RECORD);
    return new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  });
}

/** Keeps `pair` in place of any the browser kept. It is kept once this returns. */
export function keep(factory: IDBFactory, pair: CryptoKeyPair): Promise<void> {
  return used(factory, (database) => {
    const transaction = database.transaction(STORE, "readwrite");
    transaction.objectStore(STORE).put(pair, RECORD);
    return new Promise((resolve, reject) => {
      transaction.oncomplete = () => resolve();
      transaction.onabort = () => reject(transaction.error);
    });
  });
}

/** Deletes the key pair that the browser kept, if it kept one. It is gone once this returns. */
export function drop(factory: IDBFactory): Promise<void> {
  return used(factory, (database) => {
    const transaction = database.transaction(STORE, "readwrite");
    transaction.objectStore(STORE).delete(RECORD);
    return new Promise((resolve, reject) => {
      transaction.oncomplete = () => resolve();
      transaction.onabort = () => reject(transaction.error);
    });
  });
}
