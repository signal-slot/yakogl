varying highp vec2 v_coords;
const highp mat2 in1 = mat2(-0.5, 0.7, -0.4, -0.8);

void main (void)
{
    highp vec2 res = v_coords * in1;
    gl_FragColor = vec4(res.x, res.y, res.x, 1.0);
}
