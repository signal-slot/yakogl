varying lowp vec4 v_coords;
varying lowp mat4 v_mat4;

void main (void)
{
    lowp vec4 res = v_coords * v_mat4;
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);
}
