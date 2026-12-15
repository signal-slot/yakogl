uniform highp vec3 uniformValue;
void main (void)
{
    gl_FragColor = vec4(uniformValue.x);
}
