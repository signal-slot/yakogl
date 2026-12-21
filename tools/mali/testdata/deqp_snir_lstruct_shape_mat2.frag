precision mediump float;
uniform mediump mat2 u_a;
uniform mediump mat2 u_b;
varying mediump float v;
mediump float cmp2(mediump vec2 a, mediump vec2 b) { return (a.x - b.x) * (a.y - b.y); }
mediump float cmpm(mediump mat2 a, mediump mat2 b) { return cmp2(a[0], b[0]) * cmp2(a[1], b[1]); }
void main()
{
    mediump float r = v;
    r *= cmpm(u_a, mat2(1.5, -2.25, 3.0, 0.5));
    r *= cmpm(u_b, u_a);
    gl_FragColor = vec4(r, r, r, 1.0);
}
