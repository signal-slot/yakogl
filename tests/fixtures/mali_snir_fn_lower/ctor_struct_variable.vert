attribute highp vec4 a_pos;
varying mediump vec4 v_c;
struct S { float a; vec2 b; };
struct N { S s; float c; S t; };
void main()
{
    S s = S(a_pos.x, a_pos.yz);
    s.a = a_pos.w;
    N n = N(s, a_pos.w, s);
    v_c = vec4(n.c + n.t.a, n.s.a, n.s.b + n.t.b);
    gl_Position = a_pos;
}
