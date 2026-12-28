precision mediump float;
varying vec4 v;
uniform vec3 w;
void main() {
    float h = v.x;
    float a = h * 2.0;
    mat2 r = mat2(a, (h = v.y), v.z, v.w);
    gl_FragColor = vec4(r * v.xy, r[1].y, h);
}
