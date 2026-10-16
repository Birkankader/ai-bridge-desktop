/**
 * Compose multiple decorators into one
 *
 * @example
 * @applyDecorators(Expose(), ToDate('created'))
 * createdAt!: Date;
 */
export function applyDecorators(
  ...decorators: PropertyDecorator[]
): PropertyDecorator {
  return (target, propertyKey) => {
    decorators
      .slice()
      .reverse()
      .forEach((decorator) => decorator(target, propertyKey));
  };
}
