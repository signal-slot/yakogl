varying mediump vec4 v_coords;
uniform mediump int ui_one;

struct S {
    mediump float a;
    mediump vec4 b[3];
};
uniform S s;

void main()
{
    gl_FragColor = s.b[ui_one] * s.a + v_coords;
}
