const highp mat2 in0 = mat2(0.6, 0.7, -1.0, 0.4);
varying highp vec4 v_coords;

void main (void)
{
    highp vec2 res = in0 * v_coords.xy;
    gl_FragColor = vec4(res, 0.0, 1.0);
}
