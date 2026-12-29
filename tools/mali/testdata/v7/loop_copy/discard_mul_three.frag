precision highp float;
varying highp vec4 v_h;
void main() {
    float g = 0.25;
    for (int i = 0; i < 3; i++) {
        if (v_h.x > 1.75) { discard; }
        for (int j = 0; j < 2; j++) { g = g * v_h.y; }
    }
    gl_FragColor = vec4(g);
}
