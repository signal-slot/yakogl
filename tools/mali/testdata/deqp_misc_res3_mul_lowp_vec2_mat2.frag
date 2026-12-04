varying lowp vec2 v_coords;
uniform lowp mat2 u_in1;

void main (void)
{
    lowp vec2 res = v_coords * u_in1;
    gl_FragColor = vec4(res.x, res.y, res.x, 1.0);
}
