// SPDX-License-Identifier: GPL-3.0-only
// LibreCalc's additions that need Eigenmath's own types. port.py includes this at the end of
// eigenmath.c.

// The value of the bignum over 2^exponent. Its first words hold more digits than a double.
static double
port_mantissa(uint32_t *p, int *exponent)
{
	int i, n = MLENGTH(p), first = n > 3 ? n - 3 : 0;
	double d = 0.0;
	for (i = n - 1; i >= first; i--)
		d = d * 4294967296.0 + p[i];
	*exponent = 32 * first;
	return d;
}

double
port_ratio(uint32_t *a, uint32_t *b)
{
	int m, n;
	double x = port_mantissa(a, &m), y = port_mantissa(b, &n);
	return scalbn(x / y, m - n);
}

// Keeps every atom that something on the C stack may point to: the automatic variables of
// functions that evaluate with evalf(). A stale pointer only keeps an atom longer.
void
port_untag_stack(uintptr_t *from, uintptr_t *to)
{
	int i;
	for (; from < to; from++)
		for (i = 0; i < block_count; i++) {
			uintptr_t offset = *from - (uintptr_t) mem[i];
			if (offset < BLOCKSIZE * sizeof (struct atom)) {
				struct atom *p = mem[i] + offset / sizeof (struct atom);
				if (p->atomtype != FREEATOM)
					untag(p);
				break;
			}
		}
}

// Like save_symbol(), but run() restores the symbol when the evaluation fails.
static int port_saved;

void
port_save_symbol(struct atom *p)
{
	push_integer(port_saved);
	save_symbol(p);
	port_saved = tos;
}

void
port_restore_symbol(void)
{
	tos = port_saved;
	restore_symbol();
	port_saved = pop_integer();
}

void
port_restore_symbols(void)
{
	while (port_saved)
		port_restore_symbol();
}

// 1 or -1 for a real constant, 0 for zero and for anything else.
int
port_sign(struct atom *p)
{
	if (isnum(p))
		return iseqzero(p) ? 0 : isnegativenumber(p) ? -1 : 1;
	if (!isconst(p) || (car(p) == symbol(POWER) && isminusone(cadr(p))))
		return 0;
	push(p);
	floatfunc();
	p = pop();
	if (!isdouble(p) || !(fabs(p->u.d) > 1e-13))
		return 0;
	return p->u.d < 0.0 ? -1 : 1;
}

// x minus the multiple of `period` that brings it in (-period / 2, period / 2], for a constant
// with the value d.
static void
port_reduce(struct atom *x, double d, double period, int turns_of_pi)
{
	double k = ceil(d / period - 0.5 - 1e-12);
	push(x);
	if (k == 0.0 || fabs(k) > 1e9)
		return;
	push_integer(-(int) k * turns_of_pi);
	if (hasdouble(x))
		push_double(M_PI);
	else
		push_symbol(PI);
	multiply();
	add();
}

void
port_principal(void)
{
	struct atom *p = pop(), *d;
	if (isconst(p)) {
		push(p);
		floatfunc();
		d = pop();
		if (isdouble(d)) {
			port_reduce(p, d->u.d, 2.0 * M_PI, 2);
			return;
		}
	}
	push(p);
}

void
port_arctan_tan(struct atom *x)
{
	struct atom *d;
	if (isconst(x)) {
		push(x);
		floatfunc();
		d = pop();
		if (isdouble(d)) {
			port_reduce(x, d->u.d, M_PI, 1);
			return;
		}
	}
	push(x);
}

double
port_tan(double x)
{
	if (fabs(cos(x)) < 1e-15)
		stopf("tan: pole");
	return tan(x);
}

// (-1)^EXPO as a complex number. power_minusone() takes the real root for an odd denominator.
void
port_unit(struct atom *EXPO)
{
	if (!isrational(EXPO) || isinteger(EXPO) || !(EXPO->u.q.b[0] & 1)) {
		power_minusone(EXPO);
		return;
	}
	push_symbol(PI);
	push(EXPO);
	multiply();
	EXPO = pop();
	push(EXPO);
	cosfunc();
	push(imaginaryunit);
	push(EXPO);
	sinfunc();
	multiply();
	add();
}

// |f|^c, or log|f| without c.
static void
port_magnitude(struct atom *f, struct atom *c)
{
	struct atom *n = NULL;

	if (car(f) == symbol(POWER) && isinteger(caddr(f)) && port_sign(cadr(f)) < 0) {
		n = caddr(f);
		f = cadr(f);
	} else if (port_sign(f) >= 0) {
		push(f);
		if (c) {
			push(c);
			power();
		} else
			logfunc();
		return;
	}

	if (c && n) {
		push(c);
		push(n);
		multiply();
		c = pop();
	}

	push(f);
	negate();
	f = pop();

	push(f);
	if (c) {
		push(c);
		power();
	} else
		logfunc();

	if (!c && n) {
		push(n);
		multiply();
	}
}

// Whether p is z^n for a complex constant z, so that (z^n)^c isn't z^(n c).
int
port_complex_power(struct atom *p, struct atom *c)
{
	return isnum(c) && !isinteger(c) && isinteger(caddr(p)) && isconst(cadr(p)) && port_sign(cadr(p)) == 0;
}

// Pushes p^c, or log(p) without c, when negative constants or powers of -1 in p make its angle
// matter: their angles add up, and (a b)^c is a^c b^c only for the principal one.
int
port_polar(struct atom *p, struct atom *c)
{
	int h, negative = 0, matters = 0, pass;
	struct atom *f, *next, *angle = zero;

	if (!iscons(p) || (c && (!isnum(c) || isinteger(c) || (isdouble(c) && floor(c->u.d) == c->u.d))))
		return 0;

	// -cos(2) stays together: its factors are both negative.
	if (lengthf(p) == 3 && car(p) == symbol(MULTIPLY) && isminusone(cadr(p))) {
		f = caddr(p);
		if (!isnum(f) && port_sign(f) < 0 && !(car(f) == symbol(POWER) && isinteger(caddr(f)))) {
			push_symbol(c ? POWER : LOG);
			push(p);
			if (c)
				push(c);
			list(c ? 3 : 2);
			return 1;
		}
	}

	h = tos;

	for (pass = 0; pass < 2; pass++) {
		next = car(p) == symbol(MULTIPLY) ? cdr(p) : NULL;
		f = next ? car(next) : p;
		for (;;) {
			int unit = car(f) == symbol(POWER) && isminusone(cadr(f)) && isrational(caddr(f));
			if (pass) {
				if (!unit)
					port_magnitude(f, c);
			} else if (unit) {
				matters = 1;
				push(angle);
				push(caddr(f));
				add();
				angle = pop();
			} else if (port_sign(f) < 0) {
				matters = 1;
				negative++;
			} else if (car(f) == symbol(POWER) && isinteger(caddr(f)) && port_sign(cadr(f)) < 0)
				matters = 1;
			if (!next || !iscons(next = cdr(next)))
				break;
			f = car(next);
		}
		if (!matters)
			return 0;
	}

	// angle, over pi, in (-1, 1]
	push(angle);
	push_integer(negative);
	add();
	angle = pop();
	push(angle);
	push(angle);
	push_rational(-1, 2);
	multiply();
	push_rational(1, 2);
	add();
	floorfunc();
	push_integer(2);
	multiply();
	add();
	angle = pop();

	if (!iseqzero(angle)) {
		if (!c) {
			push(imaginaryunit);
			push(angle);
			if (hasdouble(p))
				push_double(M_PI);
			else
				push_symbol(PI);
			multiply_factors(3);
		} else if (isplusone(angle)) {
			push_integer(-1); // the real root of a negative number
			push(c);
			power();
		} else {
			push(angle);
			push(c);
			multiply();
			port_unit(pop());
		}
	}

	if (tos == h)
		push_integer(c ? 1 : 0);
	else if (c)
		multiply_factors(tos - h);
	else
		add_terms(tos - h);
	return 1;
}

// Replaces the matrices among the factors from `h` by their product, in order.
void
port_matrix_product(int h)
{
	int i, first = -1;
	for (i = h; i < tos; i++) {
		if (!istensor(stack[i]))
			continue;
		if (first < 0) {
			first = i;
			continue;
		}
		push(stack[first]);
		push(stack[i]);
		inner();
		stack[first] = pop();
		slice(i, 1);
		i--;
		if (!istensor(stack[first]))
			first = -1; // two vectors give a number
	}
}

void
port_matrix_power(void)
{
	int n;
	struct atom *EXPO = pop(), *BASE = pop();

	if (!istensor(BASE) || istensor(EXPO)) {
		push(BASE);
		push(EXPO);
		power();
		return;
	}

	if (!issquarematrix(BASE))
		stopf("power: square matrix expected");
	if (!isinteger(EXPO) && !(isdouble(EXPO) && floor(EXPO->u.d) == EXPO->u.d))
		stopf("power of a matrix: integer expected");

	push(EXPO);
	n = pop_integer();
	push(BASE);
	if (n < 0) {
		inv();
		n = -n;
	}
	if (n == 0) {
		pop();
		push_integer(BASE->u.tensor->dim[0]);
		list(1);
		push_symbol(UNIT);
		swap();
		cons();
		eval_unit(pop());
		return;
	}

	// Below the result so far: the base, squared for every bit of n.
	dupl();
	n--;
	while (n > 0) {
		port_poll(1);
		if (n & 1) {
			push(stack[tos - 2]);
			inner();
		}
		n >>= 1;
		if (n > 0) {
			push(stack[tos - 2]);
			push(stack[tos - 3]);
			inner();
			stack[tos - 3] = stack[tos - 1];
			pop();
		}
	}
	swap();
	pop();
}
