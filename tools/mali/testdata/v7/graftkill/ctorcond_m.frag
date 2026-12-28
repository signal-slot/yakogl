precision mediump float;
varying vec4 v;
uniform vec3 w;
void main() {
    float a = v.x * 2.0;
    mat2 r = mat2(a, v.w > w.x ? w.y : v.x * w.z, v.z, v.w);
    gl_FragColor = vec4(r * v.xy, r[1]);
}
