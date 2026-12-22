attribute highp vec4 a_pos;
varying mediump vec4 v_c;
struct S { highp float a; highp vec2 b; };
void main()
{
    S s = S(a_pos.x, a_pos.yz);
    S t;
    t = s;
    v_c = vec4(t.a, t.b, 1.0);
    gl_Position = a_pos;
}
