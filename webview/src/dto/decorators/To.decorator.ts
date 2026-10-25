import { Transform, TransformFnParams, Expose } from "class-transformer";
import { applyDecorators } from "./Compose.decorator";

// class-transformer hands over the raw JSON value as `any`; each transformer
// names the type it reads (toTitle takes a string, transformMessages unknown).
// eslint-disable-next-line @typescript-eslint/no-explicit-any -- see above
type Transformer<T> = (value: any) => T;

/**
 * General-purpose transform decorator (includes Expose)
 *
 * @example
 * // Transform from the current property name
 * @To((v) => v.toUpperCase())
 * name!: string;
 *
 * @example
 * // Transform from another field
 * @To('firstPrompt', (v) => v.substring(0, 50) || 'No title')
 * title!: string;
 */
export function To<T>(transformer: Transformer<T>): PropertyDecorator;
export function To<T>(sourceField: string, transformer: Transformer<T>): PropertyDecorator;
export function To<T>(
  sourceFieldOrTransformer: string | Transformer<T>,
  transformer?: Transformer<T>
): PropertyDecorator {
  const sourceField = typeof sourceFieldOrTransformer === 'string' ? sourceFieldOrTransformer : undefined;
  const actualTransformer = typeof sourceFieldOrTransformer === 'function' ? sourceFieldOrTransformer : transformer!;

  return applyDecorators(
    Expose(),
    Transform(({ obj, value, key }: TransformFnParams) => {
      const source = sourceField || key;
      return source in obj ? actualTransformer(obj[source]) : value;
    })
  );
}

/**
 * Date transform decorator (includes Expose)
 * @param sourceField source field name (defaults to the current property name when omitted)
 *
 * @example
 * @ToDate('created')
 * createdAt!: Date;
 */
export function ToDate(sourceField?: string): PropertyDecorator {
  return sourceField
    ? To(sourceField, (v) => new Date(v))
    : To((v) => new Date(v));
}

/**
 * Field name mapping decorator (includes Expose, no value transform)
 * @param sourceField source field name
 *
 * @example
 * @Rename('sessionId')
 * id!: string;
 */
export function Rename(sourceField: string): PropertyDecorator {
  return To(sourceField, (v) => v);
}
