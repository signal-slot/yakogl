uniform mediump int u_numIters;
varying mediump vec4 v_coord;
void main (void)
{
    highp vec4 color = v_coord;
    for (int i = 0; i < 3; i++)
        color = log2(color);
    gl_FragColor = color;
}
