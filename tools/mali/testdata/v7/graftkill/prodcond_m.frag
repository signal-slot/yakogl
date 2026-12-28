precision mediump float;
varying vec4 v;
uniform mat3 m;
uniform vec3 w;
void main() {
    vec3 n = v.xyz * 2.0;
    gl_FragColor = vec4(m * n, v.w > w.x ? w.y : v.x * w.z);
}
