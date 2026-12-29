precision mediump float;
varying vec4 v;
uniform vec3 f;
void main() {
    float s = 0.0;
    for (int x = 0; x < 3; x++) s += sin(v.x * float(x)) * f[x];
    gl_FragColor = vec4(s);
}
