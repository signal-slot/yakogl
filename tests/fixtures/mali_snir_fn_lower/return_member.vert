attribute highp vec4 a_pos;
varying mediump vec4 v_c;
struct S { float a; vec2 b; };
struct N { float c; S s; };
S inner(N n)
{
    n.c = n.c * 2.0;
    return n.s;
}
void main()
{
    N n = N(a_pos.w, S(a_pos.x, a_pos.yz));
    S s = inner(n);
    v_c = vec4(n.c, s.a, s.b);
    gl_Position = a_pos;
}
