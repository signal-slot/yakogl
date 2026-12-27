attribute highp vec4 a_pos;
varying mediump vec4 v_c;
struct S { float a; vec2 b; };
struct N { float c; S s; };
void main()
{
    N n = N(a_pos.w, S(a_pos.x, a_pos.yz));
    v_c = vec4(n.c, n.s.a, n.s.b);
    gl_Position = a_pos;
}
