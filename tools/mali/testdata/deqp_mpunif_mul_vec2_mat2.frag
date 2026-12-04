varying mediump vec2 v_coords;
uniform mediump mat2 u_in1;

void main (void)
{
    mediump vec2 res = v_coords * u_in1;
    gl_FragColor = vec4(res.x, res.y, res.x, 1.0);
}
