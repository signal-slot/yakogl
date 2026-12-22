precision mediump float;
varying mediump vec4 v_c;
struct S { float a; vec3 b; };
void main()
{
    S s = S(v_c.w, v_c.xyz);
    S t = s;
    gl_FragColor = vec4(t.b, t.a);
}
