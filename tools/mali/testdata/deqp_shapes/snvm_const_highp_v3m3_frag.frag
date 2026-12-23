varying highp vec3 v_coords;
const highp mat3 in1 = mat3(1.2, 0.1, 0.2, 0.1, 0.9, -0.1, -0.1, 0.2, 0.7);

void main (void)
{
    highp vec3 res = v_coords * in1;
    gl_FragColor = vec4(res, 1.0);
}
