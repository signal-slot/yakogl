precision mediump float;
uniform mediump mat4 u_m;
varying mediump float v;
mediump float cmp4(mediump vec4 a, mediump vec4 b) { return (a.x - b.x) * (a.y - b.y) * (a.z - b.z) * (a.w - b.w); }
mediump float cmpm(mediump mat4 a, mediump mat4 b) { return cmp4(a[0], b[0]) * cmp4(a[1], b[1]) * cmp4(a[2], b[2]) * cmp4(a[3], b[3]); }
void main()
{
    mediump float r = v;
    r *= cmpm(u_m, mat4(-7.54, -7.50, -9.18, -0.55, -8.76, 2.37, 0.85, 7.20, 5.17, 8.52, -4.48, 3.99, 5.96, 8.49, -2.57, 1.33));
    gl_FragColor = vec4(r, r, r, 1.0);
}
