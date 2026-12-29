precision mediump float;
varying vec4 v;
uniform float e;
void main() {
    float hit = 0.0;
    float d = v.x;
    for (int i = 0; i < 40; i++) {
        d = d * 0.9 + sin(d);
        if (d < e) { hit = 1.0; break; }
    }
    gl_FragColor = vec4(hit * v.y, d, hit, 1.0);
}
