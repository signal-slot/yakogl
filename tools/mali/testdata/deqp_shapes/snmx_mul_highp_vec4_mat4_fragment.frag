varying highp vec4 v_coords;
varying highp mat4 v_mat4;

void main (void)
{
    highp vec4 res = v_coords * v_mat4;
    gl_FragColor = vec4(res.x, res.y, res.z+res.w, 1.0);
}
