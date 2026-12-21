varying mediump vec4    v_color;
uniform mediump float    a, b;
void main (void) {
    gl_FragColor = v_color;
    int numIters = a < b ? int(3.0*b) : int(v_color.x);
    for (int i = 0; i < numIters; i++)
        gl_FragColor += vec4(0.1);
}
