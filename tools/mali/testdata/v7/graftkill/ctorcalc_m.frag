precision mediump float;
varying vec4 v;
void main() {
    float h = v.x * v.z;
    float a = h * 2.0;
    mat2 r = mat2(a + 1.0, (h = v.y), v.z, v.w);
    gl_FragColor = vec4(r * v.xy, r[1].y, h);
}
