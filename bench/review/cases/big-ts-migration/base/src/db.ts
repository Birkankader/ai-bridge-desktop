export type Row = Record<string, unknown>;

export interface Db {
  /** Runs one statement with its values and gives the rows, of a RETURNING clause too. */
  query(sql: string, values: readonly unknown[]): Promise<Row[]>;
}
