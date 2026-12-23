"""Dimensional checks for the bounded arithmetic accepted by recipe.evaluate."""
import ast


class Parameters(dict):
    def __init__(self):
        super().__init__()
        self.units = {'i': 'number'}

    def check(self, expression, expected):
        if not isinstance(expression, str):
            return
        if len(expression) > 512:
            raise ValueError('expression too long')
        try:
            actual = self.unit(ast.parse(expression, mode='eval').body)
        except SyntaxError as exc:
            raise ValueError(f'bad expression at column {exc.offset}') from exc
        if actual and actual != expected:
            raise ValueError(f'{expression}: expected {expected}, found {actual}')

    def unit(self, node):
        if isinstance(node, ast.Name):
            return self.units.get(node.id)
        if isinstance(node, ast.UnaryOp):
            return self.unit(node.operand)
        if isinstance(node, ast.BinOp):
            a, b = self.unit(node.left), self.unit(node.right)
            if isinstance(node.op, (ast.Add, ast.Sub)):
                if a and b and a != b:
                    raise ValueError(f'incompatible dimensions at column {node.col_offset+1}')
                return a or b
            if isinstance(node.op, ast.Div) and a and a == b:
                return 'number'
            if isinstance(node.op, ast.Div) and b in ('mm','deg'):
                raise ValueError('unsupported inverse dimension')
            if a in ('mm','deg') and b in ('mm','deg'):
                raise ValueError('unsupported product of dimensions')
            # In i*5 the literal is a pitch in the destination field's unit.
            if isinstance(node.op, ast.Mult) and {a, b} == {'number', None}:
                return None
            return a if a in ('mm','deg') else b or a
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
            units = {self.unit(arg) for arg in node.args} - {None}
            if node.func.id in ('sin_deg', 'cos_deg'):
                if units - {'deg'}:
                    raise ValueError('expected degrees')
                return 'number'
            if len(units) > 1:
                raise ValueError('mixed dimensions')
            return next(iter(units), None)
        return None
